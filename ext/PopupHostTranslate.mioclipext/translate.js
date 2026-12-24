(function translate() {
    const text = mioclip.input.text;
    if (!text || !text.trim()) return;

    const exe = (mioclip.options.exe_path || "").trim().replace(/^"(.+)"$/, "$1");
    if (!/^(?:[a-z]:[\\/]|\\\\).+\.exe$/i.test(exe)) {
        mioclip.showFailure("请在扩展设置中选择 PopupHost 的 cli.exe。");
        return;
    }

    // Pass the original selection as one argument, without a shell or clipboard.
    try {
        const result = mioclip.spawn(exe, ["-i", text], { showWindow: false });
        if (!result.ok) {
            mioclip.showFailure("无法启动 PopupHost，请检查 cli.exe 路径。" + (result.error || ""));
        }
    } catch (error) {
        mioclip.showFailure("无法启动 PopupHost：" + String(error));
    }
})();
