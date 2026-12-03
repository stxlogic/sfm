const { mkdirSync, writeFileSync } = require('node:fs');
const { homedir } = require('node:os');
const { isAbsolute, join, resolve } = require('node:path');

function desktopValue(value) {
    return value.replaceAll('\\', '\\\\').replaceAll('\n', '\\n').replaceAll('\r', '\\r');
}

function desktopArgument(value) {
    const escaped = value.replace(/["`$\\]/g, '\\$&').replaceAll('%', '%%');
    return `"${desktopValue(escaped)}"`;
}

function registerDevLauncher() {
    const configuredDataHome = process.env.XDG_DATA_HOME || '';
    const dataHome = isAbsolute(configuredDataHome)
        ? configuredDataHome : join(homedir(), '.local', 'share');
    const applications = join(dataHome, 'applications');
    const project = resolve(__dirname, '..');
    const command = [process.execPath, join(__dirname, 'tauri.cjs'), 'dev'].map(desktopArgument).join(' ');
    const entry = [
        '[Desktop Entry]',
        'Type=Application',
        'Name=Electron File Manager (Dev)',
        `Exec=${command}`,
        `Path=${desktopValue(project)}`,
        `Icon=${desktopValue(join(project, 'src-tauri', 'icons', 'icon.png'))}`,
        'StartupWMClass=Electron-file-manager-tauri',
        'NoDisplay=true',
        'Terminal=false',
        ''
    ].join('\n');

    try {
        mkdirSync(applications, { recursive: true });
        writeFileSync(join(applications, 'electron-file-manager-tauri-dev.desktop'), entry, { flag: 'wx' });
    } catch (error) {
        if (error.code !== 'EEXIST') console.warn(`Could not register the dev launcher: ${error.message}`);
    }
}

if (process.platform === 'linux') registerDevLauncher();
