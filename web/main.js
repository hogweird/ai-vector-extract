import init, { page_count, convert } from "./pkg/aivx_wasm.js";

const status = document.getElementById("status");
const out = document.getElementById("out");

await init();

async function handle(file) {
  const data = new Uint8Array(await file.arrayBuffer());
  out.innerHTML = "";
  try {
    const n = page_count(data);
    status.textContent = `${file.name}: ${n} page(s)`;
    const svg = convert(data, 0, "");
    const img = document.createElement("img");
    img.src = URL.createObjectURL(new Blob([svg], { type: "image/svg+xml" }));
    out.append(img);
  } catch (e) {
    status.textContent = `${file.name}: ${e.message ?? e}`;
  }
}

document.getElementById("file").addEventListener("change", (e) => handle(e.target.files[0]));
const drop = document.getElementById("drop");
drop.addEventListener("dragover", (e) => e.preventDefault());
drop.addEventListener("drop", (e) => {
  e.preventDefault();
  if (e.dataTransfer.files.length) handle(e.dataTransfer.files[0]);
});
