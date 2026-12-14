// Loaded only by the isolated Linux policy test bundle.
(async () => {
    const passed = [];
    const delay = ms => new Promise(resolve => setTimeout(resolve, ms));
    const initial = location.href;
    const check = (condition, name) => {
        if (!condition) throw Error(name);
        passed.push(name);
    };
    const result = document.createElement('button');
    document.body.prepend(result);
    try {
        check(await window.sfmBridge.invoke('app_info'), 'app-info');
        const denial = await window.__TAURI_INTERNALS__.invoke('plugin:window|title')
            .then(() => '', String);
        check(/not allowed|denied/i.test(denial), 'window-permission');
        const violations = [];
        document.addEventListener('securitypolicyviolation', event => violations.push(event.effectiveDirective));
        const frame = document.createElement('iframe');
        frame.src = 'data:text/html,fixture';
        document.body.append(frame);
        await delay(500);
        check(violations.includes('frame-src'), 'frame');
        check(!window.open('about:blank', '_blank'), 'popup');
        location.assign('tauri://localhost/renderer/blocked.html');
        await delay(800);
        check(location.href === initial, 'navigation');
        result.textContent = 'SFM PASS ' + passed.join(' ');
    } catch (error) {
        result.textContent = 'SFM FAIL ' + error.message + ' after ' + passed.join(' ');
    }
})();
