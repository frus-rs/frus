package dev.frus.input;

import android.app.Activity;
import android.os.Build;
import android.view.View;
import android.view.ViewTreeObserver;
import android.view.Window;
import android.view.WindowInsetsController;
import android.view.WindowManager;

/**
 * The system bars' colour and icons (issue #46), and whether they show at all
 * (milestone 898), set on the Java UI thread: the
 * Window and DecorView calls below check the thread they are made on, and the
 * native code runs on a thread of its own.
 *
 * <p>A pipe, not a policy: which colour and which icons is decided on the Rust
 * side, so that a new rule never needs a new dex. Shipped in the same dex as the
 * input bridge and loaded by the same class loader.
 */
public final class FrusSystemBars {
    private FrusSystemBars() {}

    /**
     * The window was laid out again: a bar shown or hidden moved the content rect, and the
     * native side, which nothing else tells, reads the insets again (milestone 898).
     */
    private static native void nativeBarsMoved();

    /** Whether the layout listener is on: from the first {@link #setMode} only. */
    private static boolean listening;

    /**
     * Paints both bars and chooses their icons.
     *
     * @param statusColor the status bar's colour, 0xAARRGGBB
     * @param navColor the navigation bar's colour, 0xAARRGGBB
     * @param darkStatusIcons dark icons on the status bar, for a light bar
     * @param darkNavIcons dark icons on the navigation bar
     * @param hasDivider whether to set the navigation bar's divider (API 28 and up)
     * @param dividerColor the divider's colour, 0xAARRGGBB, when {@code hasDivider}
     * @param statusContrast the status bar's contrast scrim (API 29 and up): 1 on, 0 off,
     *     -1 left as the platform has it
     * @param navContrast the same for the navigation bar
     */
    public static void apply(final Activity activity, final int statusColor, final int navColor,
            final boolean darkStatusIcons, final boolean darkNavIcons,
            final boolean hasDivider, final int dividerColor,
            final int statusContrast, final int navContrast) {
        activity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                Window window = activity.getWindow();
                if (window == null) {
                    return;
                }
                // The colours are honoured only once the window draws the bars'
                // backgrounds. It is asked for here, once the first frame is up, and
                // not in the launch theme, where it brought the white flash back
                // (see the demo's res/values/styles.xml).
                window.clearFlags(WindowManager.LayoutParams.FLAG_TRANSLUCENT_STATUS
                        | WindowManager.LayoutParams.FLAG_TRANSLUCENT_NAVIGATION);
                window.addFlags(WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS);
                window.setStatusBarColor(statusColor);
                window.setNavigationBarColor(navColor);
                if (hasDivider && Build.VERSION.SDK_INT >= 28) {
                    window.setNavigationBarDividerColor(dividerColor);
                }
                if (Build.VERSION.SDK_INT >= 29) {
                    if (statusContrast >= 0) {
                        window.setStatusBarContrastEnforced(statusContrast == 1);
                    }
                    if (navContrast >= 0) {
                        window.setNavigationBarContrastEnforced(navContrast == 1);
                    }
                }

                // A "light" bar is the platform's word for a bar that wants dark icons.
                if (Build.VERSION.SDK_INT >= 30) {
                    WindowInsetsController controller = window.getInsetsController();
                    if (controller != null) {
                        int both = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                                | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
                        int wanted = (darkStatusIcons
                                        ? WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                                        : 0)
                                | (darkNavIcons
                                        ? WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
                                        : 0);
                        controller.setSystemBarsAppearance(wanted, both);
                    }
                } else {
                    View decor = window.getDecorView();
                    int flags = decor.getSystemUiVisibility();
                    flags = darkStatusIcons
                            ? flags | View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR
                            : flags & ~View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR;
                    if (Build.VERSION.SDK_INT >= 26) {
                        flags = darkNavIcons
                                ? flags | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
                                : flags & ~View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
                    }
                    decor.setSystemUiVisibility(flags);
                }
            }
        });
    }

    /** Both bars shown: the default. */
    public static final int MODE_EDGE_TO_EDGE = 0;
    /** Both hidden; a swipe from an edge brings them back, and they stay. */
    public static final int MODE_IMMERSIVE = 1;
    /** Both hidden; a swipe shows them for a moment, over the content. */
    public static final int MODE_IMMERSIVE_STICKY = 2;
    /** Both hidden; any touch brings them back. */
    public static final int MODE_LEAN_BACK = 3;
    /** Each bar shown or hidden as asked. */
    public static final int MODE_MANUAL = 4;

    /**
     * Shows or hides the system bars.
     *
     * <p>Before API 30 only the visibility bits of the decor view's flags are touched: the
     * light-bar bits {@link #apply} set stay, and no layout flag is added, so that hiding a
     * bar hands its room to the content and the insets the native side reads drop with it.
     *
     * @param mode one of the {@code MODE_} constants
     * @param showStatus with {@link #MODE_MANUAL}, whether the status bar stays
     * @param showNav with {@link #MODE_MANUAL}, whether the navigation bar stays
     */
    /**
     * Keeps the window out of screenshots, recordings, screen sharing and the recent-apps
     * preview, or lets it be captured again: {@code FLAG_SECURE} (milestone 989). On the UI
     * thread, like every window call here.
     */
    public static void setSecure(final Activity activity, final boolean secure) {
        activity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                Window window = activity.getWindow();
                if (window == null) {
                    return;
                }
                if (secure) {
                    window.addFlags(WindowManager.LayoutParams.FLAG_SECURE);
                } else {
                    window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE);
                }
            }
        });
    }

    public static void setMode(final Activity activity, final int mode, final boolean showStatus,
            final boolean showNav) {
        activity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                Window window = activity.getWindow();
                if (window == null) {
                    return;
                }
                if (!listening) {
                    listening = true;
                    // After NativeActivity's own listener, which publishes the content rect
                    // this one tells the native side to read.
                    window.getDecorView().getViewTreeObserver().addOnGlobalLayoutListener(
                            new ViewTreeObserver.OnGlobalLayoutListener() {
                                @Override
                                public void onGlobalLayout() {
                                    try {
                                        nativeBarsMoved();
                                    } catch (UnsatisfiedLinkError e) {
                                        // An older native side: the insets follow at the
                                        // next frame instead.
                                    }
                                }
                            });
                }
                boolean status = mode == MODE_EDGE_TO_EDGE || (mode == MODE_MANUAL && showStatus);
                boolean nav = mode == MODE_EDGE_TO_EDGE || (mode == MODE_MANUAL && showNav);
                if (Build.VERSION.SDK_INT >= 30) {
                    WindowInsetsController controller = window.getInsetsController();
                    if (controller == null) {
                        return;
                    }
                    int behavior;
                    switch (mode) {
                        case MODE_IMMERSIVE:
                            behavior = WindowInsetsController.BEHAVIOR_SHOW_BARS_BY_SWIPE;
                            break;
                        case MODE_IMMERSIVE_STICKY:
                            behavior = WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE;
                            break;
                        default:
                            behavior = WindowInsetsController.BEHAVIOR_SHOW_BARS_BY_TOUCH;
                            break;
                    }
                    controller.setSystemBarsBehavior(behavior);
                    int shown = (status ? android.view.WindowInsets.Type.statusBars() : 0)
                            | (nav ? android.view.WindowInsets.Type.navigationBars() : 0);
                    int hidden = (status ? 0 : android.view.WindowInsets.Type.statusBars())
                            | (nav ? 0 : android.view.WindowInsets.Type.navigationBars());
                    if (shown != 0) {
                        controller.show(shown);
                    }
                    if (hidden != 0) {
                        controller.hide(hidden);
                    }
                } else {
                    View decor = window.getDecorView();
                    int visibility = View.SYSTEM_UI_FLAG_FULLSCREEN
                            | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                            | View.SYSTEM_UI_FLAG_IMMERSIVE
                            | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY;
                    int flags = decor.getSystemUiVisibility() & ~visibility;
                    if (!status) {
                        flags |= View.SYSTEM_UI_FLAG_FULLSCREEN;
                    }
                    if (!nav) {
                        flags |= View.SYSTEM_UI_FLAG_HIDE_NAVIGATION;
                    }
                    if (mode == MODE_IMMERSIVE) {
                        flags |= View.SYSTEM_UI_FLAG_IMMERSIVE;
                    } else if (mode == MODE_IMMERSIVE_STICKY) {
                        flags |= View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY;
                    }
                    decor.setSystemUiVisibility(flags);
                }
            }
        });
    }
}
