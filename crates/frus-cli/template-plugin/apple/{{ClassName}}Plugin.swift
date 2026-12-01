// The plugin's iOS and macOS side: what answers Rust's calls by name. `Cargo.toml` names it
// ([package.metadata.frus.plugin.apple] handler); frus compiles it, with its runtime, on a Mac.
// Every method runs on the main thread.

import Foundation
#if os(iOS)
import UIKit
#elseif os(macOS)
import IOKit.ps
#endif

final class {{ClassName}}Plugin: NSObject, FrusPluginHandler {
    private var sink: FrusPluginEventSink?
    #if os(iOS)
    private var observers: [NSObjectProtocol] = []
    #elseif os(macOS)
    private var source: CFRunLoopSource?
    #endif

    func handle(_ call: FrusPluginCall, result: FrusPluginResult) {
        switch call.method {
        case "battery":
            if let battery = Self.battery() {
                result.success(battery)
            } else {
                result.error(code: "no_battery", message: "this device has no battery", details: nil)
            }
        default:
            result.notImplemented()
        }
    }

    func listen(_ event: String, sink: FrusPluginEventSink) {
        guard event == "changed" else {
            sink.error(code: "unimplemented", message: "no event \(event)", details: nil)
            sink.endOfStream()
            return
        }
        self.sink = sink
        #if os(iOS)
        let center = NotificationCenter.default
        for name in [UIDevice.batteryLevelDidChangeNotification,
                     UIDevice.batteryStateDidChangeNotification] {
            observers.append(center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                self?.send()
            })
        }
        #elseif os(macOS)
        let context = Unmanaged.passUnretained(self).toOpaque()
        if let source = IOPSNotificationCreateRunLoopSource({ context in
            guard let context = context else { return }
            Unmanaged<{{ClassName}}Plugin>.fromOpaque(context).takeUnretainedValue().send()
        }, context)?.takeRetainedValue() {
            CFRunLoopAddSource(CFRunLoopGetMain(), source, .defaultMode)
            self.source = source
        }
        #endif
        send()
    }

    func cancel(_ event: String) {
        #if os(iOS)
        observers.forEach(NotificationCenter.default.removeObserver)
        observers.removeAll()
        #elseif os(macOS)
        if let source = source {
            CFRunLoopRemoveSource(CFRunLoopGetMain(), source, .defaultMode)
        }
        source = nil
        #endif
        sink = nil
    }

    private func send() {
        if let battery = Self.battery() {
            sink?.success(battery)
        }
    }

    /// The battery as Rust's `Battery` reads it: ["level": 0...1, "state": ...].
    private static func battery() -> [String: Any]? {
        #if os(iOS)
        let device = UIDevice.current
        device.isBatteryMonitoringEnabled = true
        let level = device.batteryLevel
        let state: String
        switch device.batteryState {
        case .charging: state = "charging"
        case .full: state = "full"
        case .unplugged: state = "discharging"
        default: state = "unknown"
        }
        return ["level": level < 0 ? 0.0 : Double(level), "state": state]
        #elseif os(macOS)
        guard let info = IOPSCopyPowerSourcesInfo()?.takeRetainedValue(),
              let list = IOPSCopyPowerSourcesList(info)?.takeRetainedValue() as? [CFTypeRef]
        else { return nil }
        for source in list {
            guard let description = IOPSGetPowerSourceDescription(info, source)?
                .takeUnretainedValue() as? [String: Any],
                  description[kIOPSTypeKey] as? String == kIOPSInternalBatteryType
            else { continue }
            let current = description[kIOPSCurrentCapacityKey] as? Int ?? 0
            let max = description[kIOPSMaxCapacityKey] as? Int ?? 100
            let charging = description[kIOPSIsChargingKey] as? Bool ?? false
            let onAC = description[kIOPSPowerSourceStateKey] as? String == kIOPSACPowerValue
            let state = charging ? "charging" : (onAC ? "full" : "discharging")
            return ["level": max > 0 ? Double(current) / Double(max) : 0.0, "state": state]
        }
        return nil
        #else
        return nil
        #endif
    }
}
