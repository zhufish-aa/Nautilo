import { existsSync, mkdirSync, readFileSync, writeFileSync, cpSync } from "node:fs";
import { prepareUi } from "./rune-ui.mjs";
import { execFileSync } from "node:child_process";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../apps/desktop-rune/upstream/", import.meta.url));
const cache = resolve(process.env.NAUTILO_RUNE_SOURCES || join(root, ".sources"));
const pins = {
  opencode: ["opencode-2.6.4", "a448ad5c1c124f63b3395a2099a9f19269282247"],
  rune: ["rune-src", "0762f0724dee1661040455f44d7d7178e71410d8"],
  psychoscript: ["psychoscript-src", "8e22e3f360341c831c7483b6fa3589da310fd180"]
};

function source(name) {
  const [dir, rev] = pins[name];
  const cwd = join(cache, dir);
  const git = (...args) => execFileSync("git", ["-c", "core.longpaths=true", ...args], { cwd, encoding: "utf8" }).trim();
  if (!existsSync(join(cwd, ".git"))) {
    mkdirSync(cwd, {recursive:true});
    git("init", "-q");
  }
  if (!existsSync(join(cwd, "LICENSE"))) {
    const sparse = name === "opencode";
    git("config", "remote.origin.url", "https://github.com/anomalyco/" + name + ".git");
    git("fetch", "-q", "--depth=1", "--no-tags", ...(sparse ? ["--filter=blob:none"] : []), "origin", rev);
    if (sparse) git("sparse-checkout", "set", "packages/desktop");
    git("checkout", "-q", "--detach", rev);
  }
  if (git("rev-parse", "HEAD") !== rev || git("status","--porcelain","--untracked-files=no")) {
    throw new Error("Unexpected upstream revision or edits in " + cwd);
  }
  return cwd;
}

// Avoid Cargo cloning both monorepos with their entire history. Keep their workspaces
// intact, replacing only pinned git edges with the same revisions on disk.
mkdirSync(root,{recursive:true});
for (const name of Object.keys(pins)) {
  const dest = join(root, name);
  const stamp = join(dest, ".nautilo-revision");
  if (existsSync(stamp) && readFileSync(stamp,"utf8") === pins[name][1]) continue;
  const src = source(name);
  console.log("Preparing " + name);
  mkdirSync(dest,{recursive:true});
  const entries = name === "opencode" ? ["packages/desktop", "LICENSE"] :
                  name === "psychoscript" ? ["rust", "LICENSE"] : ["."];
  for (const entry of entries) {
    cpSync(join(src,entry), join(dest,entry), { recursive:true, filter: p => p !== join(src,".git") });
  }
  if (name !== "psychoscript") {
    const file = join(dest,name === "opencode" ? "packages/desktop" : "", "Cargo.toml");
    const data = readFileSync(file,"utf8").replace(/^([\w-]+) = (.*)git = "https:\/\/github.com\/anomalyco\/(\w+)", rev = "([0-9a-f]+)"/gm,
      (_, key, prefix, dep, rev) => {
        if (pins[dep][1] !== rev) throw new Error("Mismatched pin: " + dep);
        const target = dep === "psychoscript" ? "../psychoscript/rust/crates/psychoscript" :
          "../../../rune/" + (key === "rune-theme-opencode" ? "themes/opencode" : "crates/" + (key === "rune-kit" ? "rune-kit-core" : key));
        return key + " = " + prefix + 'path = "' + target + '"';
      });
    writeFileSync(file,data);
  }
  writeFileSync(stamp,pins[name][1]);
}
prepareUi(root);
