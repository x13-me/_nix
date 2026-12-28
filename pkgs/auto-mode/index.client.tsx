import type { PluginClientContext } from "@getpaseo/plugin/client";
import { registerAutoModeComposerPill } from "./client/composer-pill";
import { registerDecisionTimelineRenderer } from "./client/decision-view";
import { registerSettingsScreen } from "./client/settings-screen";

export default function contribute(client: PluginClientContext) {
  const removers = [
    registerSettingsScreen(client),
    registerDecisionTimelineRenderer(client),
    registerAutoModeComposerPill(client),
    client.addCommandCenterItem({
      id: "auto-mode-settings",
      title: "Auto Mode settings",
      icon: "ShieldCheck",
      context: "global",
      keywords: ["auto", "mode", "permissions", "approvals", "provider"],
      onSelect({ openSettings }) {
        openSettings("main");
      },
    }),
  ];

  return async () => {
    for (const remove of removers.reverse()) await remove();
  };
}
