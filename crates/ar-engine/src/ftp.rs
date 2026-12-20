//! Lightweight native FTP downloader (passive mode PASV + RETR).

use anyhow::{anyhow, Result};
use std::path::Path;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use url::Url;

async fn read_reply(reader: &mut BufReader<tokio::net::tcp::OwnedReadHalf>) -> Result<(u16, String)> {
    let mut line = String::new();
    let mut full = String::new();
    let mut code = 0u16;
    loop {
        line.clear();
        let n = reader.read_line(&mut line).await?;
        if n == 0 {
            return Err(anyhow!("FTP connection closed unexpectedly"));
        }
        full.push_str(&line);
        if line.len() >= 4 {
            let parsed = line[..3].parse::<u16>().unwrap_or(0);
            let sep = line.as_bytes()[3];
            if parsed > 0 {
                code = parsed;
            }
            if sep == b' ' {
                break;
            }
        }
    }
    Ok((code, full))
}

async fn send_cmd(
    writer: &mut tokio::net::tcp::OwnedWriteHalf,
    reader: &mut BufReader<tokio::net::tcp::OwnedReadHalf>,
    cmd: &str,
) -> Result<(u16, String)> {
    writer.write_all(format!("{cmd}\r\n").as_bytes()).await?;
    writer.flush().await?;
    read_reply(reader).await
}

fn parse_pasv_addr(reply: &str) -> Result<String> {
    let start = reply.find('(').ok_or_else(|| anyhow!("Invalid PASV reply"))?;
    let end = reply[start..].find(')').ok_or_else(|| anyhow!("Invalid PASV reply"))? + start;
    let nums: Vec<u16> = reply[start + 1..end]
        .split(',')
        .filter_map(|s| s.trim().parse::<u16>().ok())
        .collect();
    if nums.len() != 6 {
        return Err(anyhow!("Malformed PASV address"));
    }
    let port = nums[4] * 256 + nums[5];
    Ok(format!("{}.{}.{}.{}:{port}", nums[0], nums[1], nums[2], nums[3]))
}

pub async fn download_ftp(url_str: &str, output_path: &Path) -> Result<u64> {
    let parsed = Url::parse(url_str)?;
    if parsed.scheme() != "ftp" {
        return Err(anyhow!("Not an ftp:// URL"));
    }
    let host = parsed.host_str().ok_or_else(|| anyhow!("Missing FTP host"))?;
    let port = parsed.port().unwrap_or(21);
    let user = if parsed.username().is_empty() { "anonymous" } else { parsed.username() };
    let pass = parsed.password().unwrap_or("ar-downloader@local");
    let path = parsed.path();

    let stream = TcpStream::connect((host, port)).await?;
    let (rh, mut wh) = stream.into_split();
    let mut reader = BufReader::new(rh);

    let (code, _) = read_reply(&mut reader).await?;
    if code >= 400 {
        return Err(anyhow!("FTP greeting rejected ({code})"));
    }
    let (code, _) = send_cmd(&mut wh, &mut reader, &format!("USER {user}")).await?;
    if code == 331 {
        let (pcode, _) = send_cmd(&mut wh, &mut reader, &format!("PASS {pass}")).await?;
        if pcode >= 400 {
            return Err(anyhow!("FTP login failed ({pcode})"));
        }
    }
    let _ = send_cmd(&mut wh, &mut reader, "TYPE I").await?;
    let (pcode, pmsg) = send_cmd(&mut wh, &mut reader, "PASV").await?;
    if pcode != 227 {
        return Err(anyhow!("PASV failed ({pcode}): {}", pmsg.trim()));
    }
    let data_addr = parse_pasv_addr(&pmsg)?;
    let mut data_stream = TcpStream::connect(data_addr).await?;

    let (rcode, rmsg) = send_cmd(&mut wh, &mut reader, &format!("RETR {path}")).await?;
    if rcode >= 400 {
        return Err(anyhow!("RETR failed ({rcode}): {}", rmsg.trim()));
    }

    let mut file = tokio::fs::File::create(output_path).await?;
    let mut total = 0u64;
    let mut buf = vec![0u8; 32 * 1024];
    loop {
        let n = data_stream.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).await?;
        total += n as u64;
    }
    file.flush().await?;
    let _ = send_cmd(&mut wh, &mut reader, "QUIT").await;
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pasv() {
        let addr = parse_pasv_addr("227 Entering Passive Mode (127,0,0,1,195,80).").unwrap();
        assert_eq!(addr, "127.0.0.1:50000");
    }
}
