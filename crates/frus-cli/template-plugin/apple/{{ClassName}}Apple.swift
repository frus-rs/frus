// The plugin's iOS and macOS side. `{{ClassName}}Api.swift`, which `frus plugins stubs` writes
// from the declaration in src/lib.rs, makes this class the plugin's handler: the calls arrive
// decoded, by their names, `Battery` and `BatteryState` are nested in it, and a method the
// declaration has and this class lacks does not compile. `Cargo.toml` names it
// ([package.metadata.frus.plugin.apple] handler); frus compiles it, with its runtime, on a Mac.
// Every method runs on the main thread.

import Foundation
#if os(iOS)
import UIKit
#elseif os(macOS)
import IOKit.ps
#endif

final class {{ClassName}}Apple: NSObject {
    private var events: FrusEmitter<Battery>?
    #if os(iOS)
    private var observers: [NSObjectProtocol] = []
    #elseif os(macOS)
    private var source: CFRunLoopSource?
    #endif

    func battery(answer: FrusAnswer<Battery>) {
        if let battery = Self.read() {
            answer.success(battery)
        } else {
            answer.error(code: "no_battery", message: "this device has no battery")
        }
    }

    func listenBatteryChanges(events: FrusEmitter<Battery>) {
        self.events = events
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
            Unmanaged<{{ClassName}}Apple>.fromOpaque(context).takeUnretainedValue().send()
        }, context)?.takeRetainedValue() {
            CFRunLoopAddSource(CFRunLoopGetMain(), source, .defaultMode)
            self.source = source
        }
        #endif
        send()
    }

    func cancelBatteryChanges() {
        #if os(iOS)
        observers.forEach(NotificationCenter.default.removeObserver)
        observers.removeAll()
        #elseif os(macOS)
        if let source = source {
            CFRunLoopRemoveSource(CFRunLoopGetMain(), source, .defaultMode)
        }
        source = nil
        #endif
        events = nil
    }

    private func send() {
        if let battery = Self.read() {
            events?.success(battery)
        }
    }

    /// The battery, now; nil without one.
    private static func read() -> Battery? {
        #if os(iOS)
        let device = UIDevice.current
        device.isBatteryMonitoringEnabled = true
        let level = device.batteryLevel
        let state: BatteryState
        switch device.batteryState {
        case .charging: state = .charging
        case .full: state = .full
        case .unplugged: state = .discharging
        default: state = .unknown
        }
        return Battery(level: level < 0 ? 0.0 : Double(level), state: state)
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
            let state: BatteryState = charging ? .charging : (onAC ? .full : .discharging)
            return Battery(level: max > 0 ? Double(current) / Double(max) : 0.0, state: state)
        }
        return nil
        #else
        return nil
        #endif
    }
}
