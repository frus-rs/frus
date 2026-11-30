package {{org}}.{{crate_name}};

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.os.BatteryManager;
import dev.frus.plugin.FrusPlugin;
import dev.frus.plugin.PluginCall;
import dev.frus.plugin.PluginEventSink;
import dev.frus.plugin.PluginResult;
import java.util.HashMap;
import java.util.Map;

/**
 * The plugin's Android side: what answers Rust's calls by name. `Cargo.toml` names it
 * ([package.metadata.frus.plugin.android] handler), and frus compiles it into the
 * application's package. Every method runs on Android's main thread.
 */
public final class {{ClassName}}Plugin extends FrusPlugin {
    private BroadcastReceiver receiver;

    @Override
    public void onCall(PluginCall call, PluginResult result) {
        switch (call.method) {
            case "battery":
                // ACTION_BATTERY_CHANGED is sticky: registering with no receiver reads it.
                Intent status = getContext().registerReceiver(
                        null, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
                if (status == null) {
                    result.error("no_battery", "this device reports no battery", null);
                } else {
                    result.success(battery(status));
                }
                break;
            default:
                result.notImplemented();
        }
    }

    @Override
    public void onListen(String event, final PluginEventSink events) {
        if (!event.equals("changed")) {
            super.onListen(event, events);
            return;
        }
        receiver = new BroadcastReceiver() {
            @Override
            public void onReceive(Context context, Intent intent) {
                events.success(battery(intent));
            }
        };
        // The current state arrives at once (sticky), then each change.
        getContext().registerReceiver(receiver, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
    }

    @Override
    public void onCancel(String event) {
        if (receiver != null) {
            getContext().unregisterReceiver(receiver);
            receiver = null;
        }
    }

    /** The battery as Rust's `Battery` reads it: {level, state}. */
    private static Map<String, Object> battery(Intent status) {
        int level = status.getIntExtra(BatteryManager.EXTRA_LEVEL, -1);
        int scale = status.getIntExtra(BatteryManager.EXTRA_SCALE, -1);
        String state;
        switch (status.getIntExtra(BatteryManager.EXTRA_STATUS, -1)) {
            case BatteryManager.BATTERY_STATUS_CHARGING:
                state = "charging";
                break;
            case BatteryManager.BATTERY_STATUS_DISCHARGING:
            case BatteryManager.BATTERY_STATUS_NOT_CHARGING:
                state = "discharging";
                break;
            case BatteryManager.BATTERY_STATUS_FULL:
                state = "full";
                break;
            default:
                state = "unknown";
        }
        Map<String, Object> battery = new HashMap<>();
        battery.put("level", level >= 0 && scale > 0 ? (double) level / scale : 0.0);
        battery.put("state", state);
        return battery;
    }
}
