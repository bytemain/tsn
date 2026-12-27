const root = document.documentElement;
const toggle = document.getElementById("theme-toggle");

function applyTheme(t) {
  root.dataset.theme = t;
  toggle.textContent = t === "dark" ? "☀ Light" : "☾ Dark";
  document.querySelectorAll("img[data-svg]").forEach((img) => {
    img.src = `/assets/${img.dataset.svg}-${t}.svg`;
  });
  try { localStorage.setItem("tsn-theme", t); } catch {}
}

applyTheme(root.dataset.theme === "light" ? "light" : "dark");
toggle.addEventListener("click", () => {
  applyTheme(root.dataset.theme === "dark" ? "light" : "dark");
});

document.querySelectorAll(".cmd-body").forEach((box) => {
  const button = box.querySelector(".copy-btn");
  const code = box.querySelector("code");
  let timer;
  button.addEventListener("click", async () => {
    clearTimeout(timer);
    try {
      await navigator.clipboard.writeText(code.textContent);
      button.textContent = "Copied!";
    } catch {
      const selection = window.getSelection();
      selection.selectAllChildren(code);
      button.textContent = "Select & Copy";
    }
    timer = setTimeout(() => (button.textContent = "Copy"), 1600);
  });
});
