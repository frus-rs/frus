// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.push;

import android.content.Context;
import dev.frus.plugin.Answer;

/** Firebase, as the rest of the plugin sees it: its code is there only with the feature. */
interface Firebase {
    /** Whether the package has a project. */
    boolean configured(Context context);

    void token(Answer<String> answer);

    void deleteToken(Answer<Void> answer);

    void subscribe(String topic, Answer<Void> answer);

    void unsubscribe(String topic, Answer<Void> answer);
}
