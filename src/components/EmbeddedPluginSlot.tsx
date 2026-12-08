import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { emit, listen } from "@tauri-apps/api/event";
import {
  PluginUiBundleDto,
  VisualizerFrameDto,
  invokeCallPluginAction,
  invokeGetPluginUiBundle,
  invokeSetVisualizerActive,
} from "../utils/audioBridge";
import {
  buildInjectedPluginHtml,
  readCurrentThemeSnapshot,
} from "../utils/pluginHtmlBridge";

interface EmbeddedPluginSlotProps {
  pluginName: string;
  mountSlot: string;
}

export const EmbeddedPluginSlot: React.FC<EmbeddedPluginSlotProps> = ({
  pluginName,
  mountSlot,
}) => {
  const [bundle, setBundle] = useState<PluginUiBundleDto | null>(null);
  const [reloadTick, setReloadTick] = useState<number>(0);
  const [isVisible, setIsVisible] = useState<boolean>(true);
  const [isPluginEnabled, setIsPluginEnabled] = useState<boolean>(true);
  const containerRef = useRef<HTMLDivElement | null>(null);
  const iframeRef = useRef<HTMLIFrameElement | null>(null);

  useEffect(() => {
    let unlistenPlugins: (() => void) | undefined;
    listen("plugins-changed", () => {
      setReloadTick((t) => t + 1);
    }).then((fn) => {
      unlistenPlugins = fn;
    });
    return () => {
      if (unlistenPlugins) unlistenPlugins();
    };
  }, []);

  useEffect(() => {
    let active = true;
    invokeGetPluginUiBundle(pluginName)
      .then((res) => {
        if (active) setBundle(res);
      })
      .catch(() => {
        if (active) setBundle(null);
      });
    return () => {
      active = false;
    };
  }, [pluginName, reloadTick]);

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;

    const updateVisibility = () => {
      const rect = el.getBoundingClientRect();
      setIsVisible(rect.width > 4 && rect.height > 4);
    };

    updateVisibility();
    const ro = new ResizeObserver(updateVisibility);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const hasVisualizerPerm = Boolean(bundle?.permissions?.includes("audio:visualizer"));

  useEffect(() => {
    if (!bundle || !hasVisualizerPerm || !isVisible || !isPluginEnabled) {
      invokeSetVisualizerActive(false);
      return;
    }

    let unlisten: (() => void) | undefined;
    let active = true;

    invokeSetVisualizerActive(true);
    listen<VisualizerFrameDto>("visualizer-frame", (event) => {
      if (!active) return;
      iframeRef.current?.contentWindow?.postMessage(
        { __sfp_visualizer: true, frame: event.payload },
        "*"
      );
    }).then((fn) => {
      if (!active) {
        fn();
      } else {
        unlisten = fn;
      }
    });

    return () => {
      active = false;
      if (unlisten) unlisten();
      invokeSetVisualizerActive(false);
    };
  }, [bundle, hasVisualizerPerm, isVisible, isPluginEnabled]);

  useEffect(() => {
    const onMessage = async (ev: MessageEvent) => {
      if (!iframeRef.current || ev.source !== iframeRef.current.contentWindow) return;
      const msg = ev.data;
      if (!msg || !msg.__sfp_req) return;

      if (msg.kind === "call") {
        try {
          const payloadStr =
            typeof msg.payload === "string" ? msg.payload : JSON.stringify(msg.payload ?? {});
          const rawResp = await invokeCallPluginAction(
            pluginName,
            String(msg.action || ""),
            payloadStr
          );
          let parsed: unknown = rawResp;
          try {
            parsed = JSON.parse(rawResp);
          } catch {}
          iframeRef.current?.contentWindow?.postMessage(
            { __sfp_res: true, id: msg.id, ok: true, data: parsed },
            "*"
          );
        } catch (err) {
          iframeRef.current?.contentWindow?.postMessage(
            { __sfp_res: true, id: msg.id, ok: false, error: String(err) },
            "*"
          );
        }
      } else if (msg.kind === "plugin_event" && msg.payload?.name) {
        if (
          msg.payload.name === "visualizer-settings-changed" &&
          msg.payload.data &&
          typeof msg.payload.data === "object" &&
          "enabled" in msg.payload.data
        ) {
          setIsPluginEnabled(Boolean((msg.payload.data as { enabled?: boolean }).enabled));
        }
        emit("plugin-custom-event", {
          pluginName,
          name: String(msg.payload.name),
          data: msg.payload.data,
        }).catch(() => {});
      }
    };

    window.addEventListener("message", onMessage);
    return () => window.removeEventListener("message", onMessage);
  }, [pluginName]);

  useEffect(() => {
    let unlistenCustom: (() => void) | undefined;
    listen<{ pluginName?: string; name?: string; data?: unknown }>(
      "plugin-custom-event",
      (event) => {
        if (event.payload?.pluginName !== pluginName || !event.payload?.name) return;
        if (
          event.payload.name === "visualizer-settings-changed" &&
          event.payload.data &&
          typeof event.payload.data === "object" &&
          "enabled" in event.payload.data
        ) {
          setIsPluginEnabled(Boolean((event.payload.data as { enabled?: boolean }).enabled));
        }
        iframeRef.current?.contentWindow?.postMessage(
          {
            __sfp_event: true,
            name: event.payload.name,
            data: event.payload.data,
          },
          "*"
        );
      }
    ).then((fn) => {
      unlistenCustom = fn;
    });

    return () => {
      if (unlistenCustom) unlistenCustom();
    };
  }, [pluginName]);

  const syncIframeTheme = useCallback(() => {
    const snap = readCurrentThemeSnapshot();
    iframeRef.current?.contentWindow?.postMessage(
      { __sfp_theme: true, ...snap },
      "*"
    );
  }, []);

  useEffect(() => {
    const observer = new MutationObserver(() => {
      syncIframeTheme();
    });
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["style", "data-theme"],
    });

    let unlistenAccent: (() => void) | undefined;
    let unlistenTheme: (() => void) | undefined;
    listen("accent-color-changed", () => {
      requestAnimationFrame(syncIframeTheme);
    }).then((fn) => {
      unlistenAccent = fn;
    });
    listen("theme-changed", () => {
      requestAnimationFrame(syncIframeTheme);
    }).then((fn) => {
      unlistenTheme = fn;
    });

    syncIframeTheme();

    return () => {
      observer.disconnect();
      if (unlistenAccent) unlistenAccent();
      if (unlistenTheme) unlistenTheme();
    };
  }, [syncIframeTheme]);

  const wrappedHtml = useMemo(() => {
    if (!bundle?.ui_html) return "";
    return buildInjectedPluginHtml(
      bundle.ui_html,
      readCurrentThemeSnapshot(),
      mountSlot
    );
  }, [bundle, mountSlot]);

  return (
    <div
      ref={containerRef}
      style={{
        width: "100%",
        height: "100%",
        minWidth: 0,
        minHeight: 0,
        display: "flex",
        alignItems: "stretch",
        justifyContent: "stretch",
        overflow: "hidden",
      }}
    >
      {bundle && (
        <iframe
          ref={iframeRef}
          title={bundle.display_name}
          sandbox="allow-scripts"
          srcDoc={wrappedHtml}
          onLoad={syncIframeTheme}
          style={{
            width: "100%",
            height: "100%",
            border: "none",
            background: "transparent",
            display: isPluginEnabled ? "block" : "none",
          }}
        />
      )}
    </div>
  );
};
