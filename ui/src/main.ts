import { mount } from "svelte";
import App from "./app/App.svelte";
import { initTheme } from "./lib/theme";
import "./lib/theme/tokens.css";
import "./app/app.css";

// index.html applied a stored light theme before the first paint; this keeps it and follows the system when asked.
initTheme();
mount(App, { target: document.getElementById("app")! });
