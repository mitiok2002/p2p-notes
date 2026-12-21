import { mount } from "svelte";
import "./app.css";

async function start() {
  const isHud = new URLSearchParams(window.location.search).get("hud") === "1";
  if (isHud) {
    const { default: VoiceHudOverlay } = await import("./components/VoiceHudOverlay.svelte");
    mount(VoiceHudOverlay, { target: document.getElementById("app")! });
    return;
  }
  // plain-browser preview during development: fake the Tauri backend
  if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) await import("./dev/mock");
  const { default: App } = await import("./App.svelte");
  mount(App, { target: document.getElementById("app")! });
}
start();
