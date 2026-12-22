import { useCallback, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";

const MQTT_RESTART_KEYS = [
  "mqtt_enabled",
  "mqtt_server",
  "mqtt_port",
  "mqtt_username",
  "mqtt_password",
  "mqtt_topic",
  "mqtt_protocol",
  "mqtt_client_id",
  "mqtt_ws_path",
  "mqtt_ssl",
  "mqtt_tls_insecure"
];

interface UseAppActionsOptions {
  t: (key: string) => string;
  mqttEnabled: boolean;
  cloudSyncEnabled: boolean;
  openConfirm: (opts: { title: string; message: string; onConfirm: () => void }) => void;
  closeConfirm: () => void;
  pushToast: (msg: string, duration?: number, action?: { label: string; onClick: () => void }) => number;
  fetchHistory: (reset?: boolean) => Promise<void>;
}

export const useAppActions = ({
  t,
  mqttEnabled: _mqttEnabled,
  cloudSyncEnabled,
  openConfirm,
  closeConfirm,
  pushToast,
  fetchHistory
}: UseAppActionsOptions) => {
  const mqttRestartTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const scheduleMqttRestart = useCallback(() => {
    if (mqttRestartTimerRef.current) clearTimeout(mqttRestartTimerRef.current);
    mqttRestartTimerRef.current = setTimeout(() => {
      mqttRestartTimerRef.current = null;
      invoke("restart_mqtt_client").catch((err) => console.error("MQTT restart failed", err));
    }, 400);
  }, []);

  const saveMqtt = useCallback(
    async (key: string, value: string) => {
      try {
        await invoke("save_setting", { key, value });
        if (MQTT_RESTART_KEYS.includes(key)) {
          scheduleMqttRestart();
        }
      } catch (err) {
        console.error("MQTT Set save failed", err);
      }
    },
    [scheduleMqttRestart]
  );

  const clearHistory = useCallback((
    contentType?: string | null,
    typeLabel?: string | null,
    keepTagged = true,
    keepPinned = true
  ) => {
    // 保留提示按当前勾选状态动态生成。
    const keepSentence = keepPinned && keepTagged
      ? t("clear_keep_both")
      : keepPinned
        ? t("clear_keep_pinned_only")
        : keepTagged
          ? t("clear_keep_tagged_only")
          : t("clear_keep_none");
    const baseMessage = contentType
      ? t("clear_confirm_message_type").replace("{type}", typeLabel || contentType)
      : t("clear_confirm_message");
    openConfirm({
      title: contentType ? t("clear_confirm_title_type").replace("{type}", typeLabel || contentType) : t("clear_confirm_title"),
      message: `${baseMessage}${keepSentence}`,
      onConfirm: async () => {
        try {
          await invoke("clear_clipboard_history", {
            contentType: contentType ?? null,
            keepTagged,
            keepPinned
          });
          fetchHistory(true);
        } catch (err) {
          console.error("清空失败", err);
        }
        closeConfirm();
      }
    });
  }, [closeConfirm, fetchHistory, openConfirm, t]);

  const handleResetSettings = useCallback(() => {
    openConfirm({
      title: t("reset_confirm"),
      message: t("reset_confirm"),
      onConfirm: async () => {
        try {
          await invoke("reset_settings");
          window.location.reload();
        } catch (err) {
          const errorMsg = t("reset_failed") + (err?.toString() || "");
          pushToast(errorMsg, 3000);
        }
        closeConfirm();
      }
    });
  }, [closeConfirm, openConfirm, pushToast, t]);

  const saveCloudSync = useCallback(
    async (key: string, value: string) => {
      try {
        if (key === "cloud_sync_enabled" && value === "false") {
          await invoke("stop_cloud_sync_client");
        }
        await invoke("save_setting", { key, value });
        const cloudKeys = [
          "cloud_sync_enabled",
          "cloud_sync_auto",
          "cloud_sync_provider",
          "cloud_sync_server",
          "cloud_sync_api_key",
          "cloud_sync_interval_sec",
          "cloud_sync_snapshot_interval_min",
          "cloud_sync_webdav_url",
          "cloud_sync_webdav_username",
          "cloud_sync_webdav_password",
          "cloud_sync_webdav_base_path",
          "cloud_sync_content_prefs"
        ];
        if (key === "cloud_sync_enabled") {
          if (value !== "false") {
            await invoke("restart_cloud_sync_client");
          }
        } else if (cloudKeys.includes(key) && cloudSyncEnabled) {
          await invoke("restart_cloud_sync_client");
        }
      } catch (err) {
        console.error("Cloud sync setting save failed", err);
      }
    },
    [cloudSyncEnabled]
  );

  return { saveMqtt, saveCloudSync, clearHistory, handleResetSettings };
};
