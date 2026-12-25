// Turns the website's "Coming soon" into a Mac download once a published release has one. The page itself then needs no script and asks nobody.
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

/** The newest published release with a .dmg: the file itself, or the release page when there are several to choose from. */
export function macDownload(releases) {
  const isMac = (a) => a.name.toLowerCase().endsWith(".dmg");
  const found = releases
    .filter((r) => !r.draft && !r.prerelease && r.assets.some(isMac))
    .sort((a, b) => Date.parse(b.published_at) - Date.parse(a.published_at))[0];
  if (!found) return "";
  const files = found.assets.filter(isMac);
  return files.length === 1 ? files[0].browser_download_url : found.html_url;
}

export function withMac(html, url) {
  if (!url) return html;
  if (!url.startsWith("https://github.com/") || /["<>\s]/.test(url)) throw Error("Unexpected Mac download address");
  const next = html.replace(/<span class="button soon">(<svg.*?<\/svg>)Download for Mac <small>Coming soon<\/small><\/span>/, (_, logo) => `<a class="button" href="${url}">${logo}Download for Mac</a>`);
  if (next === html) throw Error("The Mac button wasn't found in the page");
  return next;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const releases = JSON.parse(execFileSync("gh", ["api", `repos/${process.env.GITHUB_REPOSITORY}/releases?per_page=100`], { encoding: "utf8", maxBuffer: 16 * 1024 * 1024 }));
  const url = macDownload(releases);
  writeFileSync("site/index.html", withMac(readFileSync("site/index.html", "utf8"), url));
  console.log(url ? "Mac download: " + url : "No Mac release yet");
}
