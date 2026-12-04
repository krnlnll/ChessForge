import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@fontsource-variable/inter";
import "@fontsource-variable/space-grotesk";
import App from "./App";
import { Widget } from "./widget";
import "./styles.css";

// The desktop widget is a second window of the same app (index.html#widget).
const widget = window.location.hash === "#widget";
if (widget) document.documentElement.classList.add("is-widget");

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {widget ? <Widget /> : <App />}
  </StrictMode>,
);
