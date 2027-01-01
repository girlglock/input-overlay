function applyTheme() {
    const saved = localStorage.getItem("io_cfg_theme");
    const light = matchMedia("(prefers-color-scheme: light)").matches;

    if (saved ? saved === "classic" : light) {
        document.documentElement.dataset.theme = "classic";
    } else {
        delete document.documentElement.dataset.theme;
    }
}

applyTheme();
matchMedia("(prefers-color-scheme: light)").addEventListener("change", applyTheme);

document.addEventListener("DOMContentLoaded", () => {
    document.getElementById("themeToggle")?.addEventListener("click", () => {
        const classic = document.documentElement.dataset.theme === "classic";

        localStorage.setItem("io_cfg_theme", classic ? "2013" : "classic");
        applyTheme();
    });
});
