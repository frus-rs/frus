// The plugin's web side: what answers Rust's calls by name. `Cargo.toml` names the object
// ([package.metadata.frus.plugin.web] handler) and this script (`scripts`); frus adds the
// script to the page. A method returns the answer, or a promise of it; what it throws, as
// {code, message, details}, is Rust's PluginError.
globalThis.{{ClassName}}Plugin = {
  async battery() {
    return read(await manager());
  },

  // The first subscriber to `event` arrived: send to `sink` (success, error, end) until the
  // function returned is called.
  listen(event, sink) {
    if (event !== "changed") {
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

// Chromium browsers have the Battery Status API; Firefox and Safari do not.
async function manager() {
  if (typeof navigator === "undefined" || typeof navigator.getBattery !== "function") {
    throw { code: "unsupported", message: "this browser does not tell the battery's level" };
  }
  return navigator.getBattery();
}

function read(battery) {
  const state = battery.charging ? (battery.level >= 1 ? "full" : "charging") : "discharging";
  return { level: battery.level, state };
}
