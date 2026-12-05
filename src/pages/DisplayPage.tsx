import { AnimatePresence, motion } from "framer-motion";
import {
  Columns3,
  Copy,
  Crop,
  ImagePlay,
  Monitor,
  Pause,
  Play,
  RotateCcw,
  SlidersHorizontal,
  Square,
  Trash2,
  Volume2,
  VolumeX,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";

import { KIND_LABEL } from "@/components/library/kinds";
import { Thumbnail } from "@/components/library/Thumbnail";
import { MonitorMap } from "@/components/display/MonitorMap";
import { Button, IconButton } from "@/components/ui/Button";
import { Card, SectionTitle } from "@/components/ui/Field";
import { Segmented } from "@/components/ui/Segmented";
import { Slider } from "@/components/ui/Slider";
import { Switch } from "@/components/ui/Switch";
import { useThrottled } from "@/hooks/useThrottled";
import { useT, type MessageKey } from "@/i18n";
import { useDisplayStore } from "@/store/display";
import { useLibraryStore } from "@/store/library";
import { useUiStore } from "@/store/ui";
import { api } from "@/utils/api";
import { cn, hexToRgb, rgbToHex } from "@/utils/format";
import type { AssignmentState, FitMode, LayoutMode, RenderSettings, Wallpaper } from "@/utils/types";

const DEFAULT_ADJUSTMENTS = { brightness: 0, contrast: 1, saturation: 1, blur: 0, opacity: 1 };
const FULL_CROP = { x: 0, y: 0, width: 1, height: 1 };

function SliderRow({
  label,
  value,
  display,
  min,
  max,
  step,
  onChange,
  disabled,
}: {
  label: string;
  value: number;
  display: string;
  min: number;
  max: number;
  step: number;
  onChange: (value: number) => void;
  disabled?: boolean;
}) {
  return (
    <div className={cn("grid grid-cols-[110px_1fr_52px] items-center gap-3 py-1.5", disabled && "opacity-45")}>
      <span className="text-[13px] text-fg">{label}</span>
      <Slider value={value} min={min} max={max} step={step} onChange={onChange} disabled={disabled} label={label} />
      <span className="text-right text-xs text-muted tabular-nums">{display}</span>
    </div>
  );
}

function Panel({ title, icon, children, action }: { title: string; icon: ReactNode; children: ReactNode; action?: ReactNode }) {
  return (
    <div>
      <div className="flex items-center justify-between">
        <SectionTitle icon={icon}>{title}</SectionTitle>
        {action}
      </div>
      <Card className="p-4">{children}</Card>
    </div>
  );
}

const percent = (value: number) => `${Math.round(value * 100)}%`;
const signed = (value: number) => `${value > 0 ? "+" : ""}${Math.round(value * 100)}`;

/** Local copy of the settings that follows the backend unless the user is editing. */
function useEditableSettings(assignment: AssignmentState | null, monitorId: string | null) {
  const [local, setLocal] = useState<RenderSettings | null>(assignment?.settings ?? null);
  const lastEdit = useRef(0);
  const remote = assignment ? JSON.stringify(assignment.settings) : null;

  useEffect(() => {
    if (performance.now() - lastEdit.current > 600) setLocal(assignment?.settings ?? null);
  }, [remote, monitorId]);

  const send = useThrottled((target: string | null, settings: RenderSettings) => {
    void api.updateRenderSettings(target, settings);
  }, 50);

  const update = (mutate: (draft: RenderSettings) => void) => {
    if (!local) return;
    const next = structuredClone(local);
    mutate(next);
    lastEdit.current = performance.now();
    setLocal(next);
    send(monitorId, next);
  };
  return [local, update] as const;
}

function NowShowing({
  wallpaper,
  assignment,
  monitorId,
  phase,
  message,
}: {
  wallpaper: Wallpaper | undefined;
  assignment: AssignmentState;
  monitorId: string | null;
  phase: string | null;
  message: string | null;
}) {
  const t = useT();
  const pickFor = useUiStore((s) => s.pickFor);
  const setPage = useUiStore((s) => s.setPage);
  const playing = assignment.state === "playing";

  return (
    <Card className="flex gap-4 p-4">
      <div className="aspect-video w-56 shrink-0 overflow-hidden rounded-xl ring-1 ring-line">
        {wallpaper ? <Thumbnail wallpaper={wallpaper} live /> : <div className="h-full bg-black/30" />}
      </div>
      <div className="flex min-w-0 flex-1 flex-col">
        <div className="truncate font-display text-base font-semibold text-fg">{wallpaper?.title ?? "—"}</div>
        <div className="mt-0.5 flex items-center gap-2 text-xs text-muted">
          {wallpaper && <span>{t(KIND_LABEL[wallpaper.kind])}</span>}
          {phase && (
            <>
              <span className="text-subtle">·</span>
              <span className={cn(phase === "error" ? "text-red-500" : "")}>{t(`phase.${phase}` as MessageKey)}</span>
            </>
          )}
        </div>
        {message && <div className="mt-1 line-clamp-2 text-xs text-red-500">{message}</div>}

        <div className="mt-auto flex flex-wrap items-center gap-1.5 pt-3">
          <IconButton
            label={playing ? t("display.pause") : t("display.play")}
            onClick={() => void api.playback(playing ? "pause" : "play", monitorId)}
            className="bg-accent text-accent-contrast hover:bg-accent hover:text-accent-contrast hover:brightness-110"
          >
            {playing ? <Pause size={16} /> : <Play size={16} />}
          </IconButton>
          <IconButton label={t("display.stop")} onClick={() => void api.playback("stop", monitorId)}>
            <Square size={15} />
          </IconButton>
          <IconButton label={t("display.restart")} onClick={() => void api.playback("restart", monitorId)}>
            <RotateCcw size={15} />
          </IconButton>
          <div className="flex-1" />
          <Button
            size="sm"
            icon={<ImagePlay size={14} />}
            onClick={() => (monitorId ? pickFor(monitorId) : setPage("library"))}
          >
            {t("display.change")}
          </Button>
          <Button size="sm" variant="ghost" icon={<Trash2 size={14} />} onClick={() => void api.clearWallpaper(monitorId)}>
            {t("display.clear")}
          </Button>
        </div>
      </div>
    </Card>
  );
}

export function DisplayPage() {
  const t = useT();
  const snapshot = useDisplayStore((s) => s.snapshot);
  const target = useDisplayStore((s) => s.target);
  const setTarget = useDisplayStore((s) => s.setTarget);
  const wallpaperList = useLibraryStore((s) => s.wallpapers);
  const pickFor = useUiStore((s) => s.pickFor);
  const setPage = useUiStore((s) => s.setPage);
  const wallpapers = useMemo(() => new Map(wallpaperList.map((w) => [w.id, w])), [wallpaperList]);

  const layout = snapshot?.layout ?? "per_monitor";
  const monitors = snapshot?.monitors ?? [];
  const primary = monitors.find((m) => m.primary) ?? monitors[0];
  const effectiveTarget = layout === "per_monitor" ? target : null;
  const assignment: AssignmentState | null = snapshot
    ? effectiveTarget
      ? (snapshot.assignments[effectiveTarget] ?? null)
      : layout === "per_monitor"
        ? ((primary && snapshot.assignments[primary.id]) ?? snapshot.shared)
        : snapshot.shared
    : null;
  const wallpaper = assignment ? wallpapers.get(assignment.wallpaperId) : undefined;
  const [settings, update] = useEditableSettings(assignment, effectiveTarget);

  const statusMonitor = effectiveTarget ?? primary?.id;
  const status = snapshot?.statuses.find((s) => statusMonitor && s.monitorIds.includes(statusMonitor));
  const hasAudio = wallpaper ? ["video", "web", "url"].includes(wallpaper.kind) : false;

  const layouts: { value: LayoutMode; label: string; icon: ReactNode }[] = [
    { value: "per_monitor", label: t("layout.per_monitor"), icon: <Monitor size={14} /> },
    { value: "mirror", label: t("layout.mirror"), icon: <Copy size={14} /> },
    { value: "span", label: t("layout.span"), icon: <Columns3 size={14} /> },
  ];
  const fits: { value: FitMode; label: string }[] = [
    { value: "fill", label: t("fit.fill") },
    { value: "fit", label: t("fit.fit") },
    { value: "stretch", label: t("fit.stretch") },
    { value: "center", label: t("fit.center") },
  ];

  if (!snapshot || monitors.length === 0) {
    return (
      <div className="flex h-full items-center justify-center text-sm text-muted">{t("display.waiting")}</div>
    );
  }

  const paused = snapshot.userPaused || snapshot.systemPaused;
  const targetLabel = (id: string) => {
    const index = monitors.findIndex((m) => m.id === id);
    return t("display.monitor", { index: index + 1 });
  };

  return (
    <div className="h-full overflow-y-auto px-6 pt-2 pb-8">
      <div className="mx-auto max-w-5xl">
        <h1 className="font-display text-2xl font-semibold tracking-tight text-fg">{t("nav.display")}</h1>

        <AnimatePresence>
          {paused && (
            <motion.div
              initial={{ opacity: 0, height: 0 }}
              animate={{ opacity: 1, height: "auto" }}
              exit={{ opacity: 0, height: 0 }}
              className="overflow-hidden"
            >
              <div className="mt-4 flex items-center gap-3 rounded-xl border border-amber-500/30 bg-amber-500/10 px-4 py-3">
                <Pause size={16} className="text-amber-500" />
                <div className="min-w-0 flex-1">
                  <div className="text-sm font-medium text-fg">{t("display.pausedBanner")}</div>
                  <div className="text-xs text-muted">
                    {[...(snapshot.userPaused ? ["user_paused"] : []), ...snapshot.reasons]
                      .filter((r, i, all) => all.indexOf(r) === i)
                      .map((r) => t(`reason.${r}` as MessageKey))
                      .join(" · ")}
                  </div>
                </div>
                {snapshot.userPaused && (
                  <Button size="sm" variant="primary" icon={<Play size={14} />} onClick={() => void api.setPaused(false)}>
                    {t("titlebar.resume")}
                  </Button>
                )}
              </div>
            </motion.div>
          )}
        </AnimatePresence>

        <Card className="mt-4">
          <MonitorMap
            snapshot={snapshot}
            wallpapers={wallpapers}
            target={effectiveTarget}
            onSelect={(id) => setTarget(layout === "per_monitor" ? id : null)}
          />
          <div className="flex flex-wrap items-center gap-4 border-t border-line px-4 py-3">
            <Segmented value={layout} options={layouts} onChange={(value) => void api.setLayout(value)} />
            <span className="text-xs text-muted">{t(`layout.${layout}Hint` as MessageKey)}</span>
          </div>
          {layout === "per_monitor" && monitors.length > 1 && (
            <div className="flex flex-wrap items-center gap-1.5 border-t border-line px-4 py-3">
              <span className="mr-2 text-xs text-muted">{t("display.selectTarget")}</span>
              {[null, ...monitors.map((m) => m.id)].map((id) => (
                <button
                  key={id ?? "all"}
                  type="button"
                  onClick={() => setTarget(id)}
                  className={cn(
                    "h-7 rounded-full border px-3 text-xs font-medium transition-colors",
                    effectiveTarget === id
                      ? "border-accent bg-accent text-accent-contrast"
                      : "border-line bg-panel text-muted hover:bg-hover hover:text-fg",
                  )}
                >
                  {id ? targetLabel(id) : t("display.allMonitors")}
                </button>
              ))}
            </div>
          )}
        </Card>

        {!assignment || !settings ? (
          <Card className="mt-5 flex flex-col items-center p-10 text-center">
            <div className="flex size-14 items-center justify-center rounded-2xl bg-accent/12 text-accent">
              <ImagePlay size={26} />
            </div>
            <div className="mt-4 text-sm font-medium text-fg">{t("display.nothing")}</div>
            <Button
              className="mt-4"
              variant="primary"
              onClick={() => (effectiveTarget ? pickFor(effectiveTarget) : setPage("library"))}
            >
              {t("display.choose")}
            </Button>
          </Card>
        ) : (
          <div className="mt-5 space-y-5">
            <NowShowing
              wallpaper={wallpaper}
              assignment={assignment}
              monitorId={effectiveTarget}
              phase={status?.phase ?? null}
              message={status?.message ?? null}
            />

            <div className="grid gap-5 lg:grid-cols-2">
              <Panel title={t("display.playback")} icon={<Play size={14} />}>
                <div className="flex items-center justify-between py-1.5">
                  <span className="text-[13px] text-fg">{t("display.loop")}</span>
                  <Switch
                    checked={settings.playback.looping}
                    onChange={(looping) => update((s) => void (s.playback.looping = looping))}
                    label={t("display.loop")}
                  />
                </div>
                <div className={cn("flex items-center gap-3 py-1.5", !hasAudio && "opacity-45")}>
                  <IconButton
                    size="sm"
                    label={t("display.mute")}
                    active={settings.playback.muted}
                    disabled={!hasAudio}
                    onClick={() => update((s) => void (s.playback.muted = !s.playback.muted))}
                  >
                    {settings.playback.muted ? <VolumeX size={15} /> : <Volume2 size={15} />}
                  </IconButton>
                  <Slider
                    value={settings.playback.volume}
                    min={0}
                    max={1}
                    step={0.01}
                    disabled={!hasAudio || settings.playback.muted}
                    label={t("display.volume")}
                    onChange={(volume) => update((s) => void (s.playback.volume = volume))}
                  />
                  <span className="w-11 text-right text-xs text-muted tabular-nums">
                    {percent(settings.playback.volume)}
                  </span>
                </div>
                {!hasAudio && <div className="pb-1 text-[11px] text-subtle">{t("display.noAudio")}</div>}
                <SliderRow
                  label={t("display.speed")}
                  value={settings.playback.speed}
                  display={`${settings.playback.speed.toFixed(2)}×`}
                  min={0.25}
                  max={4}
                  step={0.05}
                  disabled={wallpaper?.kind === "image"}
                  onChange={(speed) => update((s) => void (s.playback.speed = speed))}
                />
                <div className="mt-3 border-t border-line pt-3">
                  <div className="mb-2 text-[13px] text-fg">{t("display.fit")}</div>
                  <Segmented
                    className="w-full"
                    value={settings.fit}
                    options={fits}
                    onChange={(fit) => update((s) => void (s.fit = fit))}
                  />
                  <div className="mt-3 flex items-center justify-between">
                    <span className="text-[13px] text-fg">{t("display.background")}</span>
                    <input
                      type="color"
                      className="lw-color"
                      value={rgbToHex(settings.background)}
                      onChange={(event) => {
                        const rgb = hexToRgb(event.target.value);
                        update((s) => void (s.background = rgb));
                      }}
                      aria-label={t("display.background")}
                    />
                  </div>
                </div>
              </Panel>

              <Panel
                title={t("display.adjustments")}
                icon={<SlidersHorizontal size={14} />}
                action={
                  <Button
                    size="sm"
                    variant="ghost"
                    onClick={() => update((s) => void (s.adjustments = { ...DEFAULT_ADJUSTMENTS }))}
                  >
                    {t("display.resetAdjustments")}
                  </Button>
                }
              >
                <SliderRow
                  label={t("adjust.brightness")}
                  value={settings.adjustments.brightness}
                  display={signed(settings.adjustments.brightness)}
                  min={-1}
                  max={1}
                  step={0.01}
                  onChange={(v) => update((s) => void (s.adjustments.brightness = v))}
                />
                <SliderRow
                  label={t("adjust.contrast")}
                  value={settings.adjustments.contrast}
                  display={percent(settings.adjustments.contrast)}
                  min={0}
                  max={2}
                  step={0.01}
                  onChange={(v) => update((s) => void (s.adjustments.contrast = v))}
                />
                <SliderRow
                  label={t("adjust.saturation")}
                  value={settings.adjustments.saturation}
                  display={percent(settings.adjustments.saturation)}
                  min={0}
                  max={2}
                  step={0.01}
                  onChange={(v) => update((s) => void (s.adjustments.saturation = v))}
                />
                <SliderRow
                  label={t("adjust.blur")}
                  value={settings.adjustments.blur}
                  display={t("common.px", { value: Math.round(settings.adjustments.blur) })}
                  min={0}
                  max={32}
                  step={1}
                  onChange={(v) => update((s) => void (s.adjustments.blur = v))}
                />
                <SliderRow
                  label={t("adjust.opacity")}
                  value={settings.adjustments.opacity}
                  display={percent(settings.adjustments.opacity)}
                  min={0}
                  max={1}
                  step={0.01}
                  onChange={(v) => update((s) => void (s.adjustments.opacity = v))}
                />
              </Panel>
            </div>

            {wallpaper?.kind !== "web" && wallpaper?.kind !== "url" && (
              <Panel
                title={t("display.crop")}
                icon={<Crop size={14} />}
                action={
                  <Button size="sm" variant="ghost" onClick={() => update((s) => void (s.crop = { ...FULL_CROP }))}>
                    {t("action.reset")}
                  </Button>
                }
              >
                <div className="grid gap-6 md:grid-cols-[240px_1fr]">
                  <div className="relative aspect-video overflow-hidden rounded-lg ring-1 ring-line">
                    {wallpaper && <Thumbnail wallpaper={wallpaper} />}
                    <div
                      className="absolute border-2 border-accent shadow-[0_0_0_999px_rgb(0_0_0/0.5)] transition-all duration-100"
                      style={{
                        left: `${settings.crop.x * 100}%`,
                        top: `${settings.crop.y * 100}%`,
                        width: `${settings.crop.width * 100}%`,
                        height: `${settings.crop.height * 100}%`,
                      }}
                    />
                  </div>
                  <div>
                    <SliderRow
                      label={t("crop.left")}
                      value={settings.crop.x}
                      display={percent(settings.crop.x)}
                      min={0}
                      max={0.95}
                      step={0.005}
                      onChange={(v) =>
                        update((s) => {
                          s.crop.x = v;
                          s.crop.width = Math.min(s.crop.width, 1 - v);
                        })
                      }
                    />
                    <SliderRow
                      label={t("crop.top")}
                      value={settings.crop.y}
                      display={percent(settings.crop.y)}
                      min={0}
                      max={0.95}
                      step={0.005}
                      onChange={(v) =>
                        update((s) => {
                          s.crop.y = v;
                          s.crop.height = Math.min(s.crop.height, 1 - v);
                        })
                      }
                    />
                    <SliderRow
                      label={t("crop.width")}
                      value={settings.crop.width}
                      display={percent(settings.crop.width)}
                      min={0.05}
                      max={1 - settings.crop.x}
                      step={0.005}
                      onChange={(v) => update((s) => void (s.crop.width = v))}
                    />
                    <SliderRow
                      label={t("crop.height")}
                      value={settings.crop.height}
                      display={percent(settings.crop.height)}
                      min={0.05}
                      max={1 - settings.crop.y}
                      step={0.005}
                      onChange={(v) => update((s) => void (s.crop.height = v))}
                    />
                  </div>
                </div>
              </Panel>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
