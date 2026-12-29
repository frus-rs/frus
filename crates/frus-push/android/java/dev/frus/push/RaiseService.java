// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.push;

import android.app.Service;
import android.content.Intent;
import android.os.Binder;
import android.os.IBinder;

/**
 * What a UnifiedPush distributor binds to for a moment before it sends a message, so that
 * Android lets the application work for it. It does nothing by itself.
 */
public final class RaiseService extends Service {
    @Override
    public IBinder onBind(Intent intent) {
        return new Binder();
    }
}
