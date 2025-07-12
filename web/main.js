import init, { info, convert } from "./pkg/aivx_wasm.js";

const status = document.getElementById("status");
const out = document.getElementById("out");
const boxSel = document.getElementById("box");
let current = null;

await init();

function render() {
  if (!current) return;
  const { name, data } = current;
  out.innerHTML = "";
  try {
    const meta = JSON.parse(info(data));
    const kind = meta.illustrator ? `Illustrator (v${meta.illustrator.creatorVersion ?? "?"})` : "PDF";
    const layers = meta.layers.map((l) => l.name + (l.visible ? "" : " (hidden)")).join(", ");
    status.textContent = `${name}: ${kind}, ${meta.pages.length} artboard(s)` + (layers ? `\nlayers: ${layers}` : "");
    const opts = JSON.stringify({ box: boxSel.value });
    const stem = name.replace(/\.[^.]+$/, "");
    meta.pages.forEach((_, i) => {
      const svg = convert(data, i, opts);
      const url = URL.createObjectURL(new Blob([svg], { type: "image/svg+xml" }));
      const fig = document.createElement("figure");
      const img = document.createElement("img");
      img.src = url;
      const a = document.createElement("a");
      a.href = url;
      a.download = meta.pages.length === 1 ? `${stem}.svg` : `${stem}-${i + 1}.svg`;
      a.textContent = a.download;
      const cap = document.createElement("figcaption");
      cap.append(a);
      fig.append(img, cap);
      out.append(fig);
    });
  } catch (e) {
    status.textContent = `${name}: ${e.message ?? e}`;
  }
}

async function handle(file) {
  current = { name: file.name, data: new Uint8Array(await file.arrayBuffer()) };
  render();
}

boxSel.addEventListener("change", render);
document.getElementById("file").addEventListener("change", (e) => handle(e.target.files[0]));
const drop = document.getElementById("drop");
drop.addEventListener("dragover", (e) => e.preventDefault());
drop.addEventListener("drop", (e) => {
  e.preventDefault();
  if (e.dataTransfer.files.length) handle(e.dataTransfer.files[0]);
});
