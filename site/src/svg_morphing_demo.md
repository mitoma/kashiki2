# SVG Morphing Character

Windfoil のモーフィングを使い、SVG の輪郭を直接変形して歩かせるデモです。
前後左右のキーを押している間、キャラクターが向きを変えながら歩きます。

1. 下の画面をクリックします。
2. 矢印キーを押し続けます。
3. 足、腕、顔の輪郭が次の歩行ポーズへ滑らかに変形する様子を確認します。

<script>
document.documentElement.style.setProperty(
  "--device-pixel-ratio",
  window.devicePixelRatio
);
</script>

<style>
.svg-morphing-demo {
    display: grid;
    width: calc(1024px / var(--device-pixel-ratio));
    height: calc(768px / var(--device-pixel-ratio));
    margin: 0;
    padding: 0;
    border: 0;
}
</style>

<iframe
    class="svg-morphing-demo"
    src="./svg_morphing_demo_embed.html"
    title="SVG Morphing Character"
    loading="lazy"
    scrolling="no"
></iframe>
