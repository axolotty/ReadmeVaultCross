import { marked, type MarkedExtension } from "marked";
import { markedHighlight } from "marked-highlight";
import hljs from "highlight.js";
import DOMPurify from "dompurify";

// Initialisation unique — ne jamais appeler marked.use() ailleurs
marked.use(
  markedHighlight({
    langPrefix: "hljs language-",
    highlight(code, lang) {
      const language = hljs.getLanguage(lang) ? lang : "plaintext";
      return hljs.highlight(code, { language }).value;
    },
  }) as MarkedExtension
);

marked.use({
  gfm: true,
  breaks: false,
  // Désactive le "mangling" des entités qui peut corrompre le texte Unicode
  mangle: false,
  headerIds: false,
} as any);

// Un lien de README pointe vers l'extérieur : on isole l'onglet cible plutôt
// que de laisser la page ouverte manipuler la nôtre via `window.opener`.
DOMPurify.addHook("afterSanitizeAttributes", (node) => {
  if (node.tagName === "A" && node.hasAttribute("href")) {
    node.setAttribute("target", "_blank");
    node.setAttribute("rel", "noopener noreferrer");
  }
});

// `ALLOWED_URI_REGEXP` ne suffit pas à écarter les URI `data:` : DOMPurify les
// autorise malgré elle sur les balises média (`img`, `video`, `audio`,
// `source`). Un `data:image/svg+xml` y reste inerte dans les navigateurs
// actuels — le script d'un SVG chargé via `<img>` ne s'exécute pas — mais
// l'application embarque trois moteurs différents selon la plateforme
// (WebKitGTK, WKWebView, WebView2), et un README n'a aucun besoin légitime
// d'images embarquées. On préfère refuser.
DOMPurify.addHook("uponSanitizeAttribute", (_node, data) => {
  const porteUneUrl =
    data.attrName === "src" ||
    data.attrName === "href" ||
    data.attrName === "xlink:href";
  if (porteUneUrl && /^\s*data:/i.test(data.attrValue)) {
    data.keepAttr = false;
  }
});

/**
 * Convertit du Markdown en HTML sûr à injecter dans le DOM.
 *
 * Le contenu vient de dépôts GitHub arbitraires : c'est une entrée **non
 * fiable**. `marked` ne filtre rien — il recopie tel quel le HTML brut trouvé
 * dans le Markdown, y compris `<script>`, les attributs `onerror` et les URL
 * `javascript:`. Sans le passage par DOMPurify ci-dessous, importer le README
 * d'un dépôt piégé suffisait à exécuter du code dans la webview, donc à lire le
 * jeton GitHub et à appeler les commandes Tauri de l'application.
 *
 * Le résultat est destiné à `{@html …}` dans ProjectDetail.svelte : toute
 * modification de cette fonction doit préserver l'assainissement.
 */
export function renderMarkdown(content: string): string {
  if (!content) return "";
  const brut = marked.parse(content) as string;
  return DOMPurify.sanitize(brut, {
    // Les badges et captures des README passent tous par http(s). Le cas
    // `data:`, que cette expression ne suffit pas à couvrir, est traité par le
    // crochet `uponSanitizeAttribute` ci-dessus.
    ALLOWED_URI_REGEXP: /^(?:https?|mailto|tel):/i,
    // Un README n'a aucune raison de réclamer une saisie : un faux formulaire
    // rendu dans l'application serait du hameçonnage.
    FORBID_TAGS: ["form", "input", "button", "textarea", "select", "style"],
  });
}
