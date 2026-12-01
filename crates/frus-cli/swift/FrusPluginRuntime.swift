// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

// The Swift side of frus's plugin connector (milestone 863). `frus build` compiles this file
// with the plugins' Swift, and a registry it writes (`frusPluginHandlers`: each plugin's name
// to its `handler` class), into one static library linked into the program. Rust reaches
// `FrusPluginRuntime` by name through the Objective-C runtime (frus_shell::plugin).

import Foundation

/// A plugin's Swift side: the class its `[package.metadata.frus.plugin.ios]` (or `macos`,
/// `apple`) `handler` names. frus makes one instance, with `init()`, on the first call, and
/// keeps it. Every method runs on the main thread; a call is answered once, from any thread.
///
/// ```swift
/// final class BatteryPlugin: NSObject, FrusPluginHandler {
///     func handle(_ call: FrusPluginCall, result: FrusPluginResult) {
///         switch call.method {
///         case "level": result.success(0.42)
///         default: result.notImplemented()
///         }
///     }
/// }
/// ```
@objc(FrusPluginHandler)
public protocol FrusPluginHandler: NSObjectProtocol {
    /// Answers one call from Rust, now or later, through `result`.
    @objc(handleCall:result:)
    func handle(_ call: FrusPluginCall, result: FrusPluginResult)

    /// The first Rust subscriber to `event` arrived: send what happens to `sink`.
    @objc(listen:sink:)
    optional func listen(_ event: String, sink: FrusPluginEventSink)

    /// The last Rust subscriber to `event` left: stop.
    @objc(cancel:)
    optional func cancel(_ event: String)
}

/// One call from Rust: the method's name and its arguments, decoded (`nil`, `Bool`, `Int`,
/// `Double`, `String`, `Data`, `[Any]`, `[String: Any]`; `NSNull` for a null inside a list
/// or a map).
@objc(FrusPluginCall)
public final class FrusPluginCall: NSObject {
    @objc public let method: String
    public let arguments: Any?

    init(method: String, arguments: Any?) {
        self.method = method
        self.arguments = arguments
    }

    /// The argument under `key`, when the arguments are a map.
    public func argument<T>(_ key: String) -> T? {
        (arguments as? [String: Any])?[key] as? T
    }
}

/// The answer to one call: given once, from any thread. Released without an answer, it
/// answers `cancelled`.
@objc(FrusPluginResult)
public final class FrusPluginResult: NSObject {
    private let call: UInt64
    private let lock = NSLock()
    private var done = false

    init(call: UInt64) {
        self.call = call
    }

    private func claim() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        if done { return false }
        done = true
        return true
    }

    /// Answers with `value`.
    public func success(_ value: Any?) {
        guard claim() else { return }
        do {
            FrusPluginRuntime.reply(call, ok: true, try FrusPluginCodec.encode(value))
        } catch {
            FrusPluginRuntime.reply(call, ok: false, FrusPluginCodec.encodeError(
                code: "codec", message: "\(error)", details: nil))
        }
    }

    /// Answers with an error: Rust's `PluginError` with these fields.
    @objc(errorWithCode:message:details:)
    public func error(code: String, message: String?, details: Any?) {
        guard claim() else { return }
        FrusPluginRuntime.reply(call, ok: false, FrusPluginCodec.encodeError(
            code: code, message: message ?? "", details: details))
    }

    /// Answers that this side has no such method.
    @objc public func notImplemented() {
        error(code: "unimplemented", message: "the Swift side has no such method", details: nil)
    }

    deinit {
        if !done {
            FrusPluginRuntime.reply(call, ok: false, FrusPluginCodec.encodeError(
                code: "cancelled", message: "the plugin dropped the call without answering",
                details: nil))
        }
    }
}

/// Where one event stream's values go: every Rust subscriber's. Any thread.
@objc(FrusPluginEventSink)
public final class FrusPluginEventSink: NSObject {
    private let plugin: String
    private let event: String

    init(plugin: String, event: String) {
        self.plugin = plugin
        self.event = event
    }

    /// Sends `value` to every subscriber.
    public func success(_ value: Any?) {
        do {
            FrusPluginRuntime.emit(plugin, event, kind: 0, try FrusPluginCodec.encode(value))
        } catch {
            self.error(code: "codec", message: "\(error)", details: nil)
        }
    }

    /// Sends an error; the stream goes on.
    @objc(errorWithCode:message:details:)
    public func error(code: String, message: String?, details: Any?) {
        FrusPluginRuntime.emit(plugin, event, kind: 1, FrusPluginCodec.encodeError(
            code: code, message: message ?? "", details: details))
    }

    /// Ends the stream.
    @objc public func endOfStream() {
        FrusPluginRuntime.emit(plugin, event, kind: 2, Data())
    }
}

public typealias FrusPluginReplyFn =
    @convention(c) (UInt64, Bool, UnsafePointer<UInt8>?, Int) -> Void
public typealias FrusPluginEventFn =
    @convention(c) (UnsafePointer<CChar>, UnsafePointer<CChar>, Int32, UnsafePointer<UInt8>?, Int) -> Void

/// What Rust calls, through the Objective-C runtime.
@objc(FrusPluginRuntime)
public final class FrusPluginRuntime: NSObject {
    private static var replyFn: FrusPluginReplyFn?
    private static var eventFn: FrusPluginEventFn?
    /// The plugins made so far. Main thread only.
    private static var made: [String: FrusPluginHandler] = [:]

    /// Where to answer: two C functions' addresses, from Rust, once.
    @objc(setupReply:event:)
    public static func setup(reply: UInt, event: UInt) {
        if let pointer = UnsafeRawPointer(bitPattern: reply) {
            replyFn = unsafeBitCast(pointer, to: FrusPluginReplyFn.self)
        }
        if let pointer = UnsafeRawPointer(bitPattern: event) {
            eventFn = unsafeBitCast(pointer, to: FrusPluginEventFn.self)
        }
    }

    /// A call from Rust, on Rust's thread: run on the main thread.
    @objc(invokePlugin:method:call:args:)
    public static func invoke(_ plugin: String, method: String, call: UInt64, args: Data) {
        DispatchQueue.main.async {
            let result = FrusPluginResult(call: call)
            let arguments: Any?
            do {
                arguments = try FrusPluginCodec.decode(args)
            } catch {
                result.error(code: "codec", message: "\(error)", details: nil)
                return
            }
            guard let handler = handler(plugin) else {
                result.error(code: "unavailable",
                             message: "the plugin \(plugin) has no Swift handler in this program",
                             details: nil)
                return
            }
            handler.handle(FrusPluginCall(method: method, arguments: arguments), result: result)
        }
    }

    /// A subscription starting (`on`) or ending, from Rust: run on the main thread.
    @objc(listenPlugin:event:on:)
    public static func listen(_ plugin: String, event: String, on: Bool) {
        DispatchQueue.main.async {
            let sink = FrusPluginEventSink(plugin: plugin, event: event)
            guard let handler = handler(plugin) else {
                if on {
                    sink.error(code: "unavailable",
                               message: "the plugin \(plugin) has no Swift handler in this program",
                               details: nil)
                    sink.endOfStream()
                }
                return
            }
            if on {
                if let listen = handler.listen {
                    listen(event, sink)
                } else {
                    sink.error(code: "unimplemented", message: "no event \(event)", details: nil)
                    sink.endOfStream()
                }
            } else {
                handler.cancel?(event)
            }
        }
    }

    private static func handler(_ plugin: String) -> FrusPluginHandler? {
        if let handler = made[plugin] { return handler }
        guard let make = frusPluginHandlers[plugin], let handler = make() else { return nil }
        made[plugin] = handler
        return handler
    }

    static func reply(_ call: UInt64, ok: Bool, _ bytes: Data) {
        guard let replyFn = replyFn else { return }
        bytes.withUnsafeBytes { raw in
            replyFn(call, ok, raw.bindMemory(to: UInt8.self).baseAddress, bytes.count)
        }
    }

    static func emit(_ plugin: String, _ event: String, kind: Int32, _ bytes: Data) {
        guard let eventFn = eventFn else { return }
        plugin.withCString { p in
            event.withCString { e in
                bytes.withUnsafeBytes { raw in
                    eventFn(p, e, kind, raw.bindMemory(to: UInt8.self).baseAddress, bytes.count)
                }
            }
        }
    }
}

/// The plugin wire format, as Rust writes and reads it (frus_shell::plugin::codec): a version
/// byte, then one tagged value.
public enum FrusPluginCodec {
    public static let version: UInt8 = 1

    public struct Failure: Error, CustomStringConvertible {
        public let description: String
    }

    private static let maxDepth = 128

    public static func encode(_ value: Any?) throws -> Data {
        var out: [UInt8] = [version]
        try write(&out, value, 0)
        return Data(out)
    }

    public static func encodeError(code: String, message: String, details: Any?) -> Data {
        let error: [String: Any] = [
            "code": code, "message": message, "details": details ?? NSNull(),
        ]
        if let data = try? encode(error) { return data }
        return (try? encode(["code": code, "message": message, "details": "\(details ?? "")"]))
            ?? Data([version, 0])
    }

    public static func decode(_ data: Data) throws -> Any? {
        let bytes = [UInt8](data)
        guard let first = bytes.first else { throw Failure(description: "an empty message") }
        if first == 0 || first > version {
            throw Failure(description:
                "a message of version \(first); this side reads up to version \(version)")
        }
        var at = 1
        let value = try read(bytes, &at, 0)
        if at != bytes.count {
            throw Failure(description: "\(bytes.count - at) bytes after the value")
        }
        return value is NSNull ? nil : value
    }

    private static func varint(_ out: inout [UInt8], _ value: UInt64) {
        var n = value
        while n >= 0x80 {
            out.append(UInt8(n & 0x7f) | 0x80)
            n >>= 7
        }
        out.append(UInt8(n))
    }

    private static func integer(_ out: inout [UInt8], _ n: Int64) {
        out.append(3)
        varint(&out, UInt64(bitPattern: (n << 1) ^ (n >> 63)))
    }

    private static func double(_ out: inout [UInt8], _ d: Double) {
        out.append(4)
        var bits = d.bitPattern.littleEndian
        withUnsafeBytes(of: &bits) { out.append(contentsOf: $0) }
    }

    private static func write(_ out: inout [UInt8], _ value: Any?, _ depth: Int) throws {
        if depth > maxDepth { throw Failure(description: "nested deeper than \(maxDepth)") }
        guard let value = value, !(value is NSNull) else {
            out.append(0)
            return
        }
        if let text = value as? String {
            let utf8 = Array(text.utf8)
            out.append(5)
            varint(&out, UInt64(utf8.count))
            out.append(contentsOf: utf8)
        } else if let number = value as? NSNumber {
            if CFGetTypeID(number) == CFBooleanGetTypeID() {
                out.append(number.boolValue ? 2 : 1)
            } else {
                let type = String(cString: number.objCType)
                if type == "f" || type == "d" {
                    double(&out, number.doubleValue)
                } else {
                    integer(&out, number.int64Value)
                }
            }
        } else if let data = value as? Data {
            out.append(6)
            varint(&out, UInt64(data.count))
            out.append(contentsOf: data)
        } else if let list = value as? [Any] {
            out.append(7)
            varint(&out, UInt64(list.count))
            for item in list { try write(&out, item, depth + 1) }
        } else if let map = value as? [AnyHashable: Any] {
            out.append(8)
            varint(&out, UInt64(map.count))
            for (key, item) in map {
                try write(&out, key.base, depth + 1)
                try write(&out, item, depth + 1)
            }
        } else {
            throw Failure(description: "a plugin value cannot be a \(type(of: value))")
        }
    }

    private static func byte(_ bytes: [UInt8], _ at: inout Int) throws -> UInt8 {
        guard at < bytes.count else { throw Failure(description: "the message ends inside a value") }
        defer { at += 1 }
        return bytes[at]
    }

    private static func varint(_ bytes: [UInt8], _ at: inout Int) throws -> UInt64 {
        var n: UInt64 = 0
        var shift: UInt64 = 0
        while shift < 64 {
            let b = try byte(bytes, &at)
            n |= UInt64(b & 0x7f) << shift
            if b & 0x80 == 0 { return n }
            shift += 7
        }
        throw Failure(description: "a length or integer longer than 64 bits")
    }

    private static func count(_ bytes: [UInt8], _ at: inout Int, per: UInt64) throws -> Int {
        let n = try varint(bytes, &at)
        let left = UInt64(bytes.count - at)
        if n > left / per { throw Failure(description: "a length of \(n) with \(left) bytes left") }
        return Int(n)
    }

    private static func read(_ bytes: [UInt8], _ at: inout Int, _ depth: Int) throws -> Any {
        if depth > maxDepth { throw Failure(description: "nested deeper than \(maxDepth)") }
        switch try byte(bytes, &at) {
        case 0: return NSNull()
        case 1: return false
        case 2: return true
        case 3:
            let z = try varint(bytes, &at)
            return Int(Int64(bitPattern: (z >> 1) ^ (0 &- (z & 1))))
        case 4:
            guard bytes.count - at >= 8 else { throw Failure(description: "the message ends inside a value") }
            var bits: UInt64 = 0
            for i in 0..<8 { bits |= UInt64(bytes[at + i]) << (8 * UInt64(i)) }
            at += 8
            return Double(bitPattern: bits)
        case 5:
            let n = try count(bytes, &at, per: 1)
            guard let text = String(bytes: bytes[at..<(at + n)], encoding: .utf8) else {
                throw Failure(description: "text that is not UTF-8")
            }
            at += n
            return text
        case 6:
            let n = try count(bytes, &at, per: 1)
            defer { at += n }
            return Data(bytes[at..<(at + n)])
        case 7:
            let n = try count(bytes, &at, per: 1)
            var list: [Any] = []
            list.reserveCapacity(n)
            for _ in 0..<n { list.append(try read(bytes, &at, depth + 1)) }
            return list
        case 8:
            let n = try count(bytes, &at, per: 2)
            var keys: [Any] = []
            var values: [Any] = []
            for _ in 0..<n {
                keys.append(try read(bytes, &at, depth + 1))
                values.append(try read(bytes, &at, depth + 1))
            }
            if keys.allSatisfy({ $0 is String }) {
                var map: [String: Any] = [:]
                for (k, v) in zip(keys, values) { map[k as! String] = v }
                return map
            }
            var map: [AnyHashable: Any] = [:]
            for (k, v) in zip(keys, values) {
                if let key = k as? AnyHashable { map[key] = v }
            }
            return map
        case let tag:
            throw Failure(description: "an unknown tag \(tag) (a newer writer?)")
        }
    }
}

// --- Typed sides (milestone 864) -------------------------------------------------------------
// What the Swift `frus plugins stubs` writes from a plugin's declaration hands its handler.

/// The typed answer to one call of a declared method. Given once, from any thread; released
/// without an answer, the call ends `cancelled`, as with `FrusPluginResult`.
public final class FrusAnswer<T> {
    private let result: FrusPluginResult
    private let encode: (T) -> Any?

    public init(_ result: FrusPluginResult, encode: @escaping (T) -> Any?) {
        self.result = result
        self.encode = encode
    }

    /// Answers with `value` (`()` for a method that answers nothing).
    public func success(_ value: T) {
        result.success(encode(value))
    }

    /// Answers with an error: Rust's `PluginError` with these fields.
    public func error(code: String, message: String?, details: Any? = nil) {
        result.error(code: code, message: message, details: details)
    }
}

/// Where a declared event's values go, typed: every Rust subscriber's. Any thread.
public final class FrusEmitter<T> {
    private let sink: FrusPluginEventSink
    private let encode: (T) -> Any?

    public init(_ sink: FrusPluginEventSink, encode: @escaping (T) -> Any?) {
        self.sink = sink
        self.encode = encode
    }

    /// Sends `value` to every subscriber.
    public func success(_ value: T) {
        sink.success(encode(value))
    }

    /// Sends an error; the stream goes on.
    public func error(code: String, message: String?, details: Any? = nil) {
        sink.error(code: code, message: message, details: details)
    }

    /// Ends the stream.
    public func endOfStream() {
        sink.endOfStream()
    }
}

/// A decoded value that is not the type the declaration names: where, and what it was.
public struct FrusPluginMismatch: Error, CustomStringConvertible {
    public let description: String
}

/// Reads decoded values as the types a declaration names, or throws `FrusPluginMismatch`
/// naming `at`.
public enum FrusPluginValues {
    private static func mismatch(_ at: String, _ wanted: String, _ value: Any?) -> FrusPluginMismatch {
        let got: String
        if let value = value, !(value is NSNull) {
            got = "\(type(of: value))"
        } else {
            got = "null"
        }
        return FrusPluginMismatch(description: "\(at): expected \(wanted), got \(got)")
    }

    /// Whether `value` is null.
    public static func isNull(_ value: Any?) -> Bool {
        guard let value = value else { return true }
        return value is NSNull
    }

    /// The argument `name` of a call's arguments (a map), or nil.
    public static func arg(_ arguments: Any?, _ name: String) -> Any? {
        (arguments as? [String: Any])?[name]
    }

    public static func bool(_ value: Any?, _ at: String) throws -> Bool {
        if let b = value as? Bool { return b }
        throw mismatch(at, "a boolean", value)
    }

    public static func int(_ value: Any?, _ at: String) throws -> Int {
        if let i = value as? Int { return i }
        if let d = value as? Double, d == d.rounded(), abs(d) < 9.2e18 { return Int(d) }
        throw mismatch(at, "an integer", value)
    }

    public static func double(_ value: Any?, _ at: String) throws -> Double {
        if let d = value as? Double { return d }
        if let i = value as? Int { return Double(i) }
        throw mismatch(at, "a number", value)
    }

    public static func string(_ value: Any?, _ at: String) throws -> String {
        if let s = value as? String { return s }
        throw mismatch(at, "a string", value)
    }

    public static func data(_ value: Any?, _ at: String) throws -> Data {
        if let d = value as? Data { return d }
        throw mismatch(at, "bytes", value)
    }

    public static func list(_ value: Any?, _ at: String) throws -> [Any] {
        if let l = value as? [Any] { return l }
        throw mismatch(at, "a list", value)
    }

    public static func map(_ value: Any?, _ at: String) throws -> [String: Any] {
        if let m = value as? [String: Any] { return m }
        throw mismatch(at, "a map keyed by text", value)
    }
}
