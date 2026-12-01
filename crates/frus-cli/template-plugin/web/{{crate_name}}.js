/// <reference path="./{{ClassName}}Api.d.ts" />
// @ts-check
// The plugin's web side: what answers Rust's calls by name. `Cargo.toml` names the object
// ([package.metadata.frus.plugin.web] handler) and this script (`scripts`); frus adds the
// script to the page. `{{ClassName}}Api.d.ts`, which `frus plugins stubs` writes from the
// declaration in src/lib.rs, types it: an editor (or `tsc --checkJs`) checks every method is
// here, with its arguments and answers. A method returns the answer, or a promise of it; what
// it throws, as {code, message, details}, is Rust's PluginError.
globalThis.{{ClassName}}Web = {
  async battery() {
    return read(await manager());
  },

  /**
   * The first subscriber to `event` arrived: send to `sink` (success, error, end) until the
   * function returned is called.
   * @param {string} event
   * @param {{{ClassName}}Api.Sink<{{ClassName}}Api.Battery>} sink
   */
  listen(event, sink) {
    if (event !== "battery_changes") {
      sink.error("unimplemented", `no event ${event}`, null);
      sink.end();
      return undefined;
    }
    let stop = () => {};
    manager().then(
      (battery) => {
        const send = () => sink.success(read(battery));
        battery.addEventListener("levelchange", send);
        battery.addEventListener("chargingchange", send);
        stop = () => {
          battery.removeEventListener("levelchange", send);
          battery.removeEventListener("chargingchange", send);
        };
        send();
      },
      (error) => {
        sink.error(error.code ?? "exception", error.message ?? String(error), null);
        sink.end();
      },
    );
    return () => stop();
  },
};

/**
 * Chromium browsers have the Battery Status API; Firefox and Safari do not.
 * @returns {Promise<any>}
 */
async function manager() {
  /** @type {any} */
  const nav = typeof navigator === "undefined" ? undefined : navigator;
  if (!nav || typeof nav.getBattery !== "function") {
    throw { code: "unsupported", message: "this browser does not tell the battery's level" };
  }
  return nav.getBattery();
}

/**
 * The battery as the declaration's `Battery`.
 * @param {any} battery
 * @returns {{{ClassName}}Api.Battery}
 */
function read(battery) {
  /** @type {{{ClassName}}Api.BatteryState} */
  const state = battery.charging ? (battery.level >= 1 ? "full" : "charging") : "discharging";
  return { level: battery.level, state };
}
