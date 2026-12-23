import { mount } from "svelte";
import App from "./app/App.svelte";
import { connect } from "./lib/live";
import { initTheme } from "./lib/theme";
import "./lib/theme/tokens.css";
import "./app/app.css";

// index.html applied a stored light theme before the first paint; this keeps it and follows the system when asked.
initTheme();
// The app loads once its event stream is subscribed, so no graph update falls between the two.
const load = () => mount(App, { target: document.getElementById("app")! });
if (typeof EventSource === "undefined") load();
else connect(load);
