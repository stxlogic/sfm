const { run } = require('@tauri-apps/cli');

const args = process.argv.slice(2);
if (process.platform === 'linux' && args[0] === 'dev') {
    process.env.GDK_BACKEND = 'x11';
}

run(args, 'npm run tauri').catch(error => {
    console.error(error.message);
    process.exitCode = 1;
});
