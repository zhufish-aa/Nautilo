import { join, resolve, dirname } from "node:path";
import { run, workspace } from "./rust-build.mjs";
import { nativePackaging } from "./native-packaging.mjs";
import { prepareRustSources } from "./prepare-rust-sources.mjs";
import { copyAccountNotices } from "./copy-account-notices.mjs";
import { copyFile, mkdir, readFile } from "node:fs/promises";

const { env, target, targetDirectory, plugins, executableExtension: ext, platformKey } = nativePackaging();
const dir = join(workspace, "apps", "desktop-rune");
const output = join(targetDirectory, "nautilo-rune");
const testing = process.argv.includes("--test");
const packaging = process.argv.includes("--package");
const release = packaging || process.argv.includes("--release");
const profile = release ? "release" : "debug";
const cargoProfile = release ? ["--release"] : [];
// Optimize the renderer for interactive use, keeping the existing Core/plugin build.
const preview = !release && !process.argv.includes("--debug");
const uiProfile = preview ? "preview" : profile;
const uiArgs = preview ? ["--profile", uiProfile] : cargoProfile;
const dataRoot = env.NAUTILO_USER_DATA_DIR || env.AGENTHUB_DATA_DIR || join(dirname(targetDirectory), "data");
const native = { ...env, CARGO_BUILD_JOBS: env.CARGO_BUILD_JOBS || "1", CARGO_TARGET_DIR: output, RUST_MIN_STACK: "8388608" };
// Use the upstream signed release channel in dev too. The stock Windows
// debug fallback points at OpenCode's local engine development server.
native.OPENCODE_RUNE_BUILD_CHANNEL ||= "stable";
if (process.platform === "win32") {
  native.OPENCODE_BROWSER_ENGINE_SOURCE ||= "https://opencode.ai/update/api/latest/browser-engine/opencode";
  native.OPENCODE_BROWSER_ENGINE_TRUST ||= "publisher:Anomaly Innovations, Inc https://anoma.ly/";
}
delete native.OPENCODE_RUNE_BUNDLE_I18N;
delete native.OPENCODE_RUNE_BUNDLE_ASSETS;
await run(process.execPath, ["scripts/prepare-rune.mjs"], { cwd: workspace, env: native });
if (testing) {
  await run("cargo", ["test", "--locked"], { cwd: dir, env: native });
} else {
  await run("cargo", ["build", "--locked", ...uiArgs], { cwd: dir, env: native });
  if (release || !process.argv.includes("--reuse-core")) {
    await prepareRustSources();
    await run("cargo", ["build", "--locked", "--workspace", "--target", target, ...cargoProfile],
      { cwd: join(workspace, "rust"), env });
  }
  const coreDir = join(targetDirectory, target, profile);
  const bin = join(output, uiProfile);
  const app = "nautilo" + ext;
  const daemon = "nautilo-core" + ext;
  const bundle = join(output, uiProfile + "-desktop");
  const notices = join(bundle, "nautilo-notices");
  await mkdir(notices, { recursive: true });
  await copyFile(join(dir, "assets/lucide-LICENSE"), join(notices, "lucide-LICENSE"));
  for (const name of ["opencode", "rune", "psychoscript"]) {
    await copyFile(join(dir, "upstream", name, "LICENSE"), join(notices, name + "-LICENSE"));
  }
  await copyFile(join(dir, "upstream/rune/THIRD_PARTY_NOTICES.md"), join(notices, "rune-THIRD_PARTY_NOTICES.md"));
  for (const path of [
    "themes/opencode/assets/fonts/Inter-LICENSE.txt",
    "themes/opencode/assets/fonts/IBMPlexMono-LICENSE.txt",
    "crates/rune-kit-core/assets/math/FONT_NOTICE.txt",
    "crates/rune-kit-core/assets/math/OFL.txt",
  ]) {
    await copyFile(join(dir, "upstream/rune", path), join(notices, path.split("/").at(-1)));
  }
  await copyFile(join(workspace, "apps/mobile/app/src/main/assets/font-licenses.txt"), join(notices, "NotoSansSC-LICENSE.txt"));
  const fontsDir = join(bundle, "fonts");
  await mkdir(fontsDir, { recursive: true });
  await copyFile(join(workspace, "apps/mobile/app/src/main/res/font/noto_sans_sc.ttf"), join(fontsDir, "noto_sans_sc.ttf"));
  copyAccountNotices(bundle);
  await copyFile(join(bin, app), join(bundle, app));
  await copyFile(join(coreDir, daemon), join(bundle, daemon));
  for (const id of plugins) {
    const plugin = join(bundle, "plugins", id);
    const file = "agenthub-plugin-" + id + ext;
    await mkdir(plugin, { recursive: true });
    await copyFile(join(workspace, "rust/plugins", id, "agenthub-plugin.json"), join(plugin, "agenthub-plugin.json"));
    await copyFile(join(coreDir, file), join(plugin, file));
  }
  console.log("Native desktop", bundle);
  if (packaging) {
    const { version } = JSON.parse(await readFile(join(workspace, "package.json"), "utf8"));
    const releases = resolve(env.NAUTILO_RELEASE_DIR || join(workspace, "release"));
    const archive = join(releases, "Nautilo-" + version + "-" + platformKey + (ext ? ".zip" : ".tar.gz"));
    await mkdir(releases, { recursive: true });
    await run("tar", [ext ? "-acf" : "-czf", archive, "-C", bundle, app, daemon, "fonts", "licenses", "nautilo-notices", ...plugins.map(id => "plugins/" + id)], { cwd: workspace, env });
    console.log("Native archive", archive);
  } else if (!process.argv.includes("--build-only")) {
    env.AGENTHUB_CORE_PATH = join(bundle, daemon);
    delete env.AGENTHUB_DEV_PLUGIN_DIR;
    env.AGENTHUB_NODE_PATH = process.execPath;
    env.NAUTILO_USER_DATA_DIR = dataRoot;
    await run(join(bundle, app), [], { cwd: workspace, env });
  }
}
