import { defineConfig } from "wxt";

export default defineConfig({
  // The default, .output, is hidden in Finder, so it is hard to pick in the browser.
  outDir: "dist",
  // Firefox also gets Manifest V3, so both browsers run the same code.
  manifestVersion: 3,
  manifest: ({ browser }) => ({
    name: "Universal Download Manager",
    description: "Sends links you choose to the Universal Download Manager app on this computer.",
    // No access to websites is asked for at first. activeTab covers only the page
    // you act on. The download button on videos needs the optional access below.
    permissions: ["nativeMessaging", "contextMenus", "activeTab", "scripting", "storage"],
    optional_permissions: ["downloads", "webRequest"],
    optional_host_permissions: ["http://*/*", "https://*/*"],
    icons: { 32: "icon-32.png", 128: "icon-128.png" },
    ...(browser === "firefox"
      ? { browser_specific_settings: { gecko: { id: "extension@udm.example", strict_min_version: "128.0" } } }
      : {
          // A public key. It only keeps the extension's id the same on every computer.
          key: "MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAjruOSbMS2x5cQE6EoRlZFbtCCXe7pfOYT0i5K1LSPuRciDpDYTbF2M6e+RRVisLbujPej99huBuPaN+EGNlUS53J8ztPs47d3T8O8+DjWS1Sdl1c0IslxVjl/6itBER23fKqAMDUSP1T3sIqEXPVI1d6Ri7BpaF2e1T4WDuGczollAPVu8qYm71+0GkA5b+UDw69p0ShiW/gZ2EphRCa0Lt5JAaiTmV7LjH+lwa/tEMxv7HfxVkEP4OIVyDuyx/CBDa5W1iy3i1uhG+eaTv/P6R2JI+c+5UmiLo1ZOVTjARoQfkfyo7+/xBs5QT7m76dFXIZb5D418EwkDy5TlzQkwIDAQAB",
          minimum_chrome_version: "120",
        }),
  }),
});
