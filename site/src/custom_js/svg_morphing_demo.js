const status = document.getElementById("svg-morphing-demo-status");

const load = async () => {
    try {
        const wasm = await import("../wasm/svg_morphing_demo/svg_morphing_demo.js");
        await wasm.default();
        status.remove();
    } catch (error) {
        console.error(error);
        status.textContent =
            "SVG Morphing Character の読み込みに失敗しました。サイト用 WASM を生成してください。";
    }
};

load();
