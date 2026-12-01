package {{org}}.{{crate_name}};

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.os.BatteryManager;
import dev.frus.plugin.Answer;
import dev.frus.plugin.Emitter;

/**
 * The plugin's Android side. It extends {@link {{ClassName}}Api}, which `frus plugins stubs`
 * writes from the declaration in `src/lib.rs`: the calls arrive decoded, by their names, and a
 * method the declaration has and this class lacks does not compile. `Cargo.toml` names this
 * class ([package.metadata.frus.plugin.android] handler), and frus compiles both into the
 * application's package. Every method runs on Android's main thread.
 */
public final class {{ClassName}}Android extends {{ClassName}}Api {
    private BroadcastReceiver receiver;

    @Override
    public void battery(Answer<Battery> answer) {
        // ACTION_BATTERY_CHANGED is sticky: registering with no receiver reads it.
        Intent status = getContext().registerReceiver(
                null, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
        if (status == null) {
            answer.error("no_battery", "this device reports no battery", null);
        } else {
            answer.success(read(status));
        }
    }

    @Override
    public void listenBatteryChanges(final Emitter<Battery> events) {
        receiver = new BroadcastReceiver() {
            @Override
            public void onReceive(Context context, Intent intent) {
                events.success(read(intent));
            }
        };
        // The current state arrives at once (sticky), then each change.
        getContext().registerReceiver(receiver, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
    }

    @Override
    public void cancelBatteryChanges() {
        if (receiver != null) {
            getContext().unregisterReceiver(receiver);
            receiver = null;
        }
    }

    /** The battery an ACTION_BATTERY_CHANGED intent tells. */
    private static Battery read(Intent status) {
        int level = status.getIntExtra(BatteryManager.EXTRA_LEVEL, -1);
        int scale = status.getIntExtra(BatteryManager.EXTRA_SCALE, -1);
        BatteryState state;
        switch (status.getIntExtra(BatteryManager.EXTRA_STATUS, -1)) {
            case BatteryManager.BATTERY_STATUS_CHARGING:
                state = BatteryState.CHARGING;
                break;
            case BatteryManager.BATTERY_STATUS_DISCHARGING:
            case BatteryManager.BATTERY_STATUS_NOT_CHARGING:
                state = BatteryState.DISCHARGING;
                break;
            case BatteryManager.BATTERY_STATUS_FULL:
                state = BatteryState.FULL;
                break;
            default:
                state = BatteryState.UNKNOWN;
        }
        return new Battery(level >= 0 && scale > 0 ? (double) level / scale : 0.0, state);
    }
}
