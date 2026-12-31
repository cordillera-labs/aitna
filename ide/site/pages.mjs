/** The HTML of the showcase site. `up` is the way from the page to the site root. */
const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);

const NAME = "Aitna";
const ABOUT = "Aitna is a typed language for 3D form. One file describes a whole family of models.";

// The font of the headlines has no accents.
const plain = (s) => esc(s.normalize("NFD").replace(/[\u0300-\u036f]/g, ""));

function page(site, { up, path, title, text, image, body, index = true }) {
  const address = site.url + path;
  const { width, height } = site.preview;
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${esc(title)}</title>
<meta name="description" content="${esc(text)}">
${index ? `<link rel="canonical" href="${esc(address)}">
<meta property="og:type" content="website">
<meta property="og:site_name" content="${NAME}">
<meta property="og:title" content="${esc(title)}">
<meta property="og:description" content="${esc(text)}">
<meta property="og:url" content="${esc(address)}">
<meta property="og:image" content="${esc(site.url + image.path)}">
<meta property="og:image:width" content="${width}">
<meta property="og:image:height" content="${height}">
<meta property="og:image:alt" content="${esc(image.alt)}">
<meta name="twitter:card" content="summary_large_image">` : '<meta name="robots" content="noindex">'}
<meta name="color-scheme" content="dark">
<meta name="theme-color" content="#0b0e10">
<link rel="icon" href="${up}${site.icon}">
<link rel="preload" href="${up}${site.font}" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="${up}${site.css}">
<script type="module" src="${up}${site.script}"></script>
</head>
<body>
${body}
</body>
</html>
`;
}

const poster = (m, up, sizes, extra = "") => {
  const { width, height, files } = m.poster;
  return `<img src="${up}${files.at(-1).path}" srcset="${files.map((f) => `${up}${f.path} ${f.width}w`).join(", ")}"`
    + ` sizes="${sizes}" width="${width}" height="${height}" alt="${esc(m.alt)}"${extra}>`;
};
const viewer = (m, up, attributes, image) =>
  `<aitna-view src="${up}${m.glb}" view="${m.view.join()}"${m.start ? ` start="${m.start}"` : ""}${m.pieces ? ` pieces="${up}${m.pieces}" apart="${m.apart || 0}"` : ""}${attributes}>${image}</aitna-view>`;

const header = (site, up, home = "") => {
  const name = `<img src="${up}${site.mark}" alt="" width="34" height="34">${NAME}`;
  return `<header>
  <p>${home ? `<a href="${home}">${name}</a>` : `<strong>${name}</strong>`}</p>
  <nav><a class="go" href="${site.repository}">GitHub</a></nav>
</header>`;
};

export function indexPage(site) {
  const [first] = site.models;
  return page(site, {
    up: "", path: "", title: NAME, text: ABOUT, image: { path: `${first.name}/preview.jpg`, alt: first.alt },
    body: `${header(site, "")}
<main class="index">
  <h1>Every file is a family of models</h1>
  <p>${ABOUT} Open a model and move its sliders: the compiler runs in your browser and builds it again.</p>
  <ul>
${site.models.map((m, i) => `    <li><a href="${m.name}/">
      <div class="plate">${viewer(m, "", " passive hover", poster(m, "", i ? "(min-width: 900px) 50vw, 100vw" : "100vw", i ? ' loading="lazy"' : ' fetchpriority="high"'))}</div>
      <h2>${plain(m.title)}</h2>
    </a></li>`).join("\n")}
  </ul>
</main>`,
  });
}

export function modelPage(site, m) {
  return page(site, {
    up: "../", path: `${m.name}/`, title: `${m.title} · ${NAME}`, text: m.text,
    image: { path: `${m.name}/preview.jpg`, alt: m.alt },
    body: `${header(site, "../", "../")}
<main class="model">
  <div class="stage">${viewer(m, "../", ` level="sliders" source="../${m.code}" name="${m.name}"${m.manual ? ` manual="${Object.entries(m.manual).map((pair) => pair.join(":")).join()}" poses="${m.poses.join()}"` : ""}${m.first ? ` first="${m.first.join()}"` : ""}${m.labels ? ` labels="${esc(JSON.stringify(m.labels))}"` : ""}`, poster(m, "../", "(min-width: 760px) 75vw, 100vw", ' fetchpriority="high"'))}</div>
  <div class="about">
    <h1>${plain(m.title)}</h1>
    <p>${esc(m.text)}</p>
    <p class="source"><a href="${site.repository}/blob/main/${m.source}">${m.lines} lines of Aitna</a></p>
  </div>
</main>`,
  });
}

export const notFoundPage = (site) => page(site, {
  up: new URL(site.url).pathname, path: "404.html", title: `Not found · ${NAME}`, text: ABOUT, index: false,
  body: `${header(site, new URL(site.url).pathname, new URL(site.url).pathname)}
<main class="index"><h1>There is no page here</h1></main>`,
});
