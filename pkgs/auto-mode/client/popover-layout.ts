import type { ViewStyle } from "react-native";

export const POPOVER_ROOT_STYLE = {
  flexGrow: 0,
  flexShrink: 1,
  minHeight: 0,
  width: "100%",
} satisfies ViewStyle;

export function shouldShowPopoverTitle(compact: boolean): boolean {
  return !compact;
}
