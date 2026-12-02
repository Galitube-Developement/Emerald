// Short vibrations on Android. On a computer (`tauri dev`) the plugin is missing and
// these do nothing.
import { impactFeedback, selectionFeedback, notificationFeedback } from "@tauri-apps/plugin-haptics";

const quiet = (p: Promise<unknown>) => p.catch(() => undefined);

export const haptic = {
  /** A long press was recognised or something was picked up. */
  press: () => void quiet(impactFeedback("medium")),
  /** A swipe crossed the point where letting go will act. */
  tick: () => void quiet(selectionFeedback()),
  success: () => void quiet(notificationFeedback("success")),
  warning: () => void quiet(notificationFeedback("warning")),
};
