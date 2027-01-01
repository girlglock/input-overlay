//renders pages/<name>.md for the #name in the url, so back/forward and shared links just work
const page = document.getElementById("page");
const tocLinks = [...document.querySelectorAll(".docs-toc a[href^='#']")];
const firstPage = tocLinks[0].hash.slice(1);

async function showPage() {
    const name = location.hash.slice(1) || firstPage;

    try {
        const response = await fetch(`pages/${name}.md`);

        if (!response.ok) {
            throw new Error(response.status);
        }

        page.innerHTML = marked.parse(await response.text());
    } catch {
        page.innerHTML = `<h1>page not found</h1><p>there is no page called "${name}", <a href="#${firstPage}">back to the overview</a></p>`;
    }

    tocLinks.forEach(link => link.classList.toggle("active", link.hash === "#" + name));
    window.scrollTo(0, 0);
}

window.addEventListener("hashchange", showPage);
showPage();
