import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
// The UI fonts, bundled so it needs no network (see --font-ui).
import "@fontsource-variable/inter";
import "@fontsource-variable/geist-mono";
// Tokens and page rules first, so component styles come after them.
import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/controls.css";
import App from "./App.tsx";
import { startAppearance } from "./lib/appearance";

// Light or dark before anything is drawn.
startAppearance();

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
