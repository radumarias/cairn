import { mount } from "svelte";
import App from "./app/App.svelte";
import { initTheme } from "./lib/theme";
import "./lib/theme/tokens.css";
import "./app/app.css";

// Before the first paint: the stored theme (dark by default) is on <html> already.
initTheme();
mount(App, { target: document.getElementById("app")! });
