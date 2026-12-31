const status = document.getElementById("svg-morphing-demo-status");

const load = async () => {
    try {
        const wasm = await import("../wasm/svg_morphing_demo/svg_morphing_demo.js");
        await wasm.default();
        const canvas = document.getElementById("kashikishi-area");
        const keyCodes = new Set(["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"]);
        window.addEventListener("keydown", (event) => {
            if (!keyCodes.has(event.code)) {
                return;
            }
            event.preventDefault();
            wasm.set_arrow_pressed(event.code, true);
        });
        window.addEventListener("keyup", (event) => {
            if (!keyCodes.has(event.code)) {
                return;
            }
            event.preventDefault();
            wasm.set_arrow_pressed(event.code, false);
        });
        window.addEventListener("blur", () => {
            for (const code of keyCodes) {
                wasm.set_arrow_pressed(code, false);
            }
        });
        canvas.addEventListener("pointerdown", () => canvas.focus());
        status.remove();
    } catch (error) {
        console.error(error);
        status.textContent =
            "SVG Morphing Character の読み込みに失敗しました。サイト用 WASM を生成してください。";
    }
};

load();
