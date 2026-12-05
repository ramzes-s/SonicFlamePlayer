import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import readline from "node:readline";
import { fileURLToPath } from "node:url";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const rootDir = fs.realpathSync.native(path.resolve(__dirname, ".."));

function getAppVersion() {
  try {
    const pkg = JSON.parse(fs.readFileSync(path.join(rootDir, "package.json"), "utf8"));
    if (pkg && typeof pkg.version === "string" && pkg.version.trim()) {
      return pkg.version.trim();
    }
  } catch {}
  return "1.0.0";
}

const args = process.argv.slice(2);

function promptUser(query) {
  const rl = readline.createInterface({
    input: process.stdin,
    output: process.stdout,
  });
  return new Promise((resolve) => {
    rl.question(query, (ans) => {
      rl.close();
      resolve(ans.trim());
    });
  });
}

function openFolder(targetPath) {
  if (!fs.existsSync(targetPath)) {
    fs.mkdirSync(targetPath, { recursive: true });
  }
  spawn("explorer.exe", [targetPath], { detached: true, stdio: "ignore" }).unref();
}

async function determineMode() {
  if (args.includes("-h") || args.includes("--help")) {
    console.log("\nИспользование: node scripts/build.mjs [опция]");
    console.log("  --all        Собрать всё (EXE + Инсталлятор)");
    console.log("  --exe        Собрать только EXE (портативная версия)");
    console.log("  --installer  Собрать только Установщик (Setup Installer)\n");
    process.exit(0);
  }

  if (args.includes("--exe")) return "exe";
  if (args.includes("--installer")) return "installer";
  if (args.includes("--all")) return "all";

  // Interactive menu if run with no arguments
  while (true) {
    console.clear();
    console.log("============================================================");
    console.log("       🔥 SonicFlame Player — Сборщик релизов 🔥");
    console.log("============================================================");
    console.log("");
    console.log("  [1] Собрать ВСЁ: EXE и Установщик (Рекомендуется)");
    console.log("  [2] Собрать только EXE (Быстрая сборка без инсталлятора)");
    console.log("  [3] Собрать только Установщик (Setup Installer)");
    console.log("  [4] Открыть папку dist-bin с готовыми файлами");
    console.log("  [0] Выход");
    console.log("");
    console.log("============================================================");

    const answer = await promptUser("Выберите действие [1, 2, 3, 4, 0]: ");

    if (answer === "1") return "all";
    if (answer === "2") return "exe";
    if (answer === "3") return "installer";
    if (answer === "4") {
      openFolder(path.join(rootDir, "dist-bin"));
      console.log("\nПапка dist-bin открыта в Проводнике.\n");
      await new Promise((r) => setTimeout(r, 1200));
      continue;
    }
    if (answer === "0") {
      process.exit(0);
    }

    console.log("\nНеверный ввод. Попробуйте снова.\n");
    await new Promise((r) => setTimeout(r, 1000));
  }
}

function runTauriBuild(mode) {
  const tauriArgs = ["tauri", "build"];
  if (mode === "exe") {
    tauriArgs.push("--no-bundle");
  } else {
    tauriArgs.push("--bundles", "nsis");
  }

  return new Promise((resolve, reject) => {
    const cmdStr = `npx tauri ${tauriArgs.slice(1).join(" ")}`;
    console.log(`\n[1/3] Запуск Tauri сборки (${cmdStr})...\n`);
    const proc = spawn(cmdStr, {
      cwd: rootDir,
      stdio: "inherit",
      shell: true,
    });

    proc.on("error", (err) => reject(err));
    proc.on("close", (code) => {
      if (code === 0) {
        resolve();
      } else {
        reject(new Error(`Tauri build завершился с кодом ошибки: ${code}`));
      }
    });
  });
}

function formatSize(bytes) {
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB (${bytes.toLocaleString("ru-RU")} байт)`;
}

function safeCopyFile(src, dest, friendlyName) {
  try {
    fs.copyFileSync(src, dest);
    return true;
  } catch (err) {
    if (err.code === "EBUSY" || err.code === "EPERM") {
      console.warn(`\n⚠️  Внимание: ${friendlyName} сейчас запущен и заблокирован Windows.`);
      console.warn(`   Закройте работающее приложение, чтобы обновить файл по пути:`);
      console.warn(`   ${dest}\n`);
      return false;
    }
    console.warn(`\n⚠️  Не удалось скопировать ${friendlyName}: ${err.message}\n`);
    return false;
  }
}

async function copyArtifacts(mode, appVersion) {
  console.log("\n[2/3] Копирование и подготовка готовых файлов...");

  const distBinDir = path.join(rootDir, "dist-bin");
  if (!fs.existsSync(distBinDir)) {
    fs.mkdirSync(distBinDir, { recursive: true });
  }

  const artifacts = [];
  const releaseDir = path.join(rootDir, "src-tauri", "target", "release");
  const exeSource = path.join(releaseDir, "sonicflame-newplayer.exe");
  const versionedExeName = `SonicFlame Player v${appVersion}.exe`;
  const versionedSetupName = `SonicFlame-Setup v${appVersion}.exe`;

  // Handle standalone exe
  if (mode === "exe" || mode === "all") {
    if (fs.existsSync(exeSource)) {
      const targetInDist = path.join(distBinDir, versionedExeName);
      const targetInRoot = path.join(rootDir, versionedExeName);

      // Remove legacy unversioned EXE if not locked
      for (const oldPath of [
        path.join(distBinDir, "SonicFlame Player.exe"),
        path.join(rootDir, "SonicFlame Player.exe"),
      ]) {
        if (fs.existsSync(oldPath)) {
          try { fs.unlinkSync(oldPath); } catch {}
        }
      }

      const okDist = safeCopyFile(exeSource, targetInDist, `dist-bin/${versionedExeName}`);
      const okRoot = safeCopyFile(exeSource, targetInRoot, `${versionedExeName} (в корне проекта)`);

      const stats = fs.statSync(exeSource);
      const chosenPath = okDist ? targetInDist : (okRoot ? targetInRoot : exeSource);

      artifacts.push({
        name: `${versionedExeName} (Портативная версия)`,
        path: chosenPath,
        size: formatSize(stats.size),
        status: okDist || okRoot ? "Готов" : "Собран в target/release (заблокирован)",
      });
    } else {
      console.warn(`[!] Предупреждение: файл ${exeSource} не найден.`);
    }
  }

  // Handle installer
  if (mode === "installer" || mode === "all") {
    const nsisDir = path.join(releaseDir, "bundle", "nsis");
    if (fs.existsSync(nsisDir)) {
      const exeCandidates = fs
        .readdirSync(nsisDir)
        .filter((f) => f.toLowerCase().endsWith(".exe"))
        .map((f) => {
          const full = path.join(nsisDir, f);
          const mtimeMs = fs.statSync(full).mtimeMs;
          return { name: f, full, mtimeMs };
        })
        .sort((a, b) => b.mtimeMs - a.mtimeMs);

      const matched =
        exeCandidates.find((c) => c.name.includes(`_${appVersion}_`) || c.name.includes(appVersion)) ||
        exeCandidates[0];
      const setupFile = matched?.name;
      if (setupFile) {
        const setupSource = path.join(nsisDir, setupFile);
        const targetInDist = path.join(distBinDir, versionedSetupName);
        const targetInRoot = path.join(rootDir, versionedSetupName);

        for (const oldPath of [
          path.join(distBinDir, "SonicFlame-Setup.exe"),
          path.join(rootDir, "SonicFlame-Setup.exe"),
        ]) {
          if (fs.existsSync(oldPath)) {
            try { fs.unlinkSync(oldPath); } catch {}
          }
        }

        const okDist = safeCopyFile(setupSource, targetInDist, `dist-bin/${versionedSetupName}`);
        const okRoot = safeCopyFile(setupSource, targetInRoot, `${versionedSetupName} (в корне проекта)`);

        const stats = fs.statSync(setupSource);
        const chosenPath = okDist ? targetInDist : (okRoot ? targetInRoot : setupSource);

        artifacts.push({
          name: `${versionedSetupName} (Установщик)`,
          path: chosenPath,
          size: formatSize(stats.size),
          status: okDist || okRoot ? "Готов" : "Собран в bundle/nsis",
        });
      } else {
        console.warn(`[!] Предупреждение: файл инсталлятора в ${nsisDir} не найден.`);
      }
    } else {
      console.warn(`[!] Предупреждение: папка ${nsisDir} не найдена.`);
    }
  }

  // Copy distributable standalone plugins (*.sfp) so the user can install them via "Добавить плагин"
  const pluginsDistSrc = path.join(rootDir, "plugins-dist");
  const availablePluginsDir = path.join(distBinDir, "available-plugins");
  if (fs.existsSync(pluginsDistSrc)) {
    const sfpFiles = fs.readdirSync(pluginsDistSrc).filter((f) => f.toLowerCase().endsWith(".sfp"));
    if (sfpFiles.length > 0) {
      fs.mkdirSync(availablePluginsDir, { recursive: true });
      for (const file of sfpFiles) {
        const srcPath = path.join(pluginsDistSrc, file);
        const destPath = path.join(availablePluginsDir, file);
        if (safeCopyFile(srcPath, destPath, `dist-bin/available-plugins/${file}`)) {
          const st = fs.statSync(destPath);
          artifacts.push({
            name: `Пакет плагина ${file}`,
            path: destPath,
            size: `${st.size.toLocaleString("ru-RU")} байт`,
            status: "Автономный WASM+UI (.sfp)",
          });
        }
      }
    }
  }

  return artifacts;
}

async function main() {
  const mode = await determineMode();
  const appVersion = getAppVersion();

  console.log("\n============================================================");
  console.log(`   🔥 SonicFlame Player v${appVersion} — Сборка запущена 🔥`);
  console.log("============================================================");
  console.log(`Режим: ${
    mode === "exe"
      ? "Только EXE (портативная версия)"
      : mode === "installer"
      ? "Только Установщик (Setup Installer)"
      : "Полная сборка (EXE + Установщик)"
  }`);
  console.log(`Папка назначения: ${path.join(rootDir, "dist-bin")}`);
  console.log("------------------------------------------------------------\n");

  const startTime = Date.now();

  try {
    await runTauriBuild(mode);
    const artifacts = await copyArtifacts(mode, appVersion);

    const elapsed = ((Date.now() - startTime) / 1000).toFixed(1);
    console.log("\n[3/3] Сборка успешно завершена!");
    console.log("============================================================");
    console.log(`⏱ Время выполнения: ${elapsed} сек.`);
    console.log("------------------------------------------------------------");
    console.log("Готовые релизные файлы:\n");

    for (const art of artifacts) {
      console.log(`  📦 ${art.name}`);
      console.log(`     Статус: ${art.status}`);
      console.log(`     Размер: ${art.size}`);
      console.log(`     Путь:   ${art.path}\n`);
    }

    console.log("============================================================\n");
    openFolder(path.join(rootDir, "dist-bin"));
  } catch (err) {
    console.error("\n❌ Ошибка при сборке:", err.message);
    process.exit(1);
  }
}

main();
