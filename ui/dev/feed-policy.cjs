// Exercise the same Blood-generated rules in the offline Node and Chromium fixtures.
const { execFileSync } = require("node:child_process");
const path = require("node:path");
module.exports = JSON.parse(execFileSync(process.env.BLOOD || "blood", ["run", "treogram.feed.main"], {
  cwd: path.resolve(__dirname, "../../blood"), encoding: "utf8", windowsHide: true,
}));
