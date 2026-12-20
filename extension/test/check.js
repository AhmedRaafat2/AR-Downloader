const assert = require("assert");
const { cleanTitle, buildFileName, extFromMime, qualityFromUrl } = require("../background.js");

assert.strictEqual(cleanTitle("(3) Sample Video - YouTube"), "Sample Video");
assert.strictEqual(cleanTitle("Sample Video [1080p]"), "Sample Video");
assert.strictEqual(cleanTitle("Sample Video (720p)"), "Sample Video");
assert.strictEqual(buildFileName("My Movie [1080p]", "mp4"), "My Movie.mp4");
assert.strictEqual(buildFileName("Track: Demo?", "m4a"), "Track_ Demo_.m4a");
assert.strictEqual(extFromMime("video/webm"), "webm");
assert.strictEqual(extFromMime("audio/mp4"), "m4a");
assert.strictEqual(qualityFromUrl("https://example.com/v/720p/stream.mp4"), "720p");

console.log("AR-Downloader extension tests passed!");
