import { mount } from "svelte";
import "./app.css";
import App from "./App.svelte";

async function start() {
  // plain-browser preview during development: fake the Tauri backend
  if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) await import("./dev/mock");
  mount(App, { target: document.getElementById("app")! });
}
start();
