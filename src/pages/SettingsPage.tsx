import { open } from "@tauri-apps/plugin-dialog";
import {
  Bell,
  Cpu,
  Database,
  FolderOpen,
  Gauge,
  HardDrive,
  Info,
  Monitor,
  PauseCircle,
  Play,
  Plus,
  Power,
  RotateCcw,
  Palette,
  X,
} from "lucide-react";
import { useCallback, useEffect, useState, type ReactNode } from "react";

import logo from "@/assets/logo.png";
import { Button } from "@/components/ui/Button";
import { Card, SectionTitle, Select, SettingRow, TextInput } from "@/components/ui/Field";
import { Segmented } from "@/components/ui/Segmented";
import { Slider } from "@/components/ui/Slider";
import { Switch } from "@/components/ui/Switch";
import { LANGUAGES, useLanguage, useT, type MessageKey } from "@/i18n";
import { useDisplayStore } from "@/store/display";
import { useSettingsStore } from "@/store/settings";
import { useUiStore } from "@/store/ui";
import { api, errorMessage } from "@/utils/api";
import { cn, formatBytes } from "@/utils/format";
import type { CacheUsage, FitMode, GpuPreference, PerformanceProfile, ThemeSetting } from "@/utils/types";

const ACCENTS = ["#3b82f6", "#6366f1", "#8b5cf6", "#d946ef", "#ec4899", "#f43f5e", "#f97316", "#eab308", "#22c55e", "#14b8a6", "#06b6d4", "#64748b"];

function Section({ id, title, icon, children }: { id: string; title: string; icon: ReactNode; children: ReactNode }) {
  return (
    <section id={id} className="scroll-mt-4">
      <SectionTitle icon={icon}>{title}</SectionTitle>
      <Card>{children}</Card>
    </section>
  );
}

function ProfileCard({
  active,
  title,
  hint,
  onClick,
}: {
  active: boolean;
  title: string;
  hint: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={cn(
        "flex flex-col items-start rounded-xl border p-3 text-left transition-colors",
        active ? "border-accent bg-accent/10" : "border-line bg-panel hover:bg-hover",
      )}
    >
      <span className={cn("text-[13px] font-semibold", active ? "text-accent" : "text-fg")}>{title}</span>
      <span className="mt-1 text-[11px] leading-snug text-muted">{hint}</span>
    </button>
  );
}

function GameList({ games, onChange }: { games: string[]; onChange: (games: string[]) => void }) {
  const t = useT();
  const [draft, setDraft] = useState("");
  const add = () => {
    let name = draft.trim().split(/[\\/]/).pop() ?? "";
    if (!name) return;
    if (!name.toLowerCase().endsWith(".exe")) name += ".exe";
    if (!games.some((g) => g.toLowerCase() === name.toLowerCase())) onChange([...games, name]);
    setDraft("");
  };
  return (
    <div>
      <div className="flex gap-2">
        <TextInput
          value={draft}
          placeholder={t("autopause.gamePlaceholder")}
          onChange={(event) => setDraft(event.target.value)}
          onKeyDown={(event) => event.key === "Enter" && add()}
          spellCheck={false}
        />
        <Button icon={<Plus size={15} />} onClick={add} disabled={!draft.trim()}>
          {t("action.add")}
        </Button>
      </div>
      {games.length > 0 && (
        <div className="mt-3 flex flex-wrap gap-1.5">
          {games.map((game) => (
            <span
              key={game}
              className="flex h-7 items-center gap-1 rounded-full border border-line bg-panel pr-1 pl-3 text-xs text-fg"
            >
              {game}
              <button
                type="button"
                aria-label={t("action.remove")}
                onClick={() => onChange(games.filter((g) => g !== game))}
                className="rounded-full p-0.5 text-subtle hover:bg-hover hover:text-fg"
              >
                <X size={12} />
              </button>
            </span>
          ))}
        </div>
      )}
    </div>
  );
}

export function SettingsPage() {
  const t = useT();
  const language = useLanguage();
  const settings = useSettingsStore((s) => s.settings);
  const system = useSettingsStore((s) => s.system);
  const update = useSettingsStore((s) => s.update);
  const snapshot = useDisplayStore((s) => s.snapshot);
  const toast = useUiStore((s) => s.toast);
  const [cache, setCache] = useState<CacheUsage | null>(null);

  const refreshCache = useCallback(() => {
    void api.getCacheUsage().then(setCache);
  }, []);
  useEffect(refreshCache, [refreshCache]);

  if (!settings || !system) return null;

  const clearCache = async (kind: "thumbnails" | "webview" | "logs") => {
    try {
      const freed = await api.clearCache(kind);
      toast({ kind: "success", title: t("cache.cleared", { size: formatBytes(freed, language) }) });
    } catch (error) {
      toast({ kind: "error", title: errorMessage(error) });
    }
    refreshCache();
  };

  const chooseStorage = async () => {
    const dir = await open({ directory: true, multiple: false });
    if (typeof dir === "string") update((s) => void (s.library.storageDir = dir));
  };

  const profiles: PerformanceProfile[] = ["auto", "low", "balanced", "high", "custom"];
  const custom = settings.performance.custom;
  const hasBattery = system.hardware.hasBattery;
  const renderer = snapshot?.renderer;

  return (
    <div className="h-full overflow-y-auto px-6 pt-2 pb-10">
      <div className="mx-auto max-w-3xl space-y-7">
        <h1 className="font-display text-2xl font-semibold tracking-tight text-fg">{t("nav.settings")}</h1>

        <Section id="appearance" title={t("settings.appearance")} icon={<Palette size={14} />}>
          <SettingRow label={t("settings.theme")}>
            <Segmented
              value={settings.appearance.theme}
              options={(["system", "dark", "light"] as ThemeSetting[]).map((value) => ({
                value,
                label: t(`theme.${value}` as MessageKey),
              }))}
              onChange={(theme) => update((s) => void (s.appearance.theme = theme))}
            />
          </SettingRow>
          <SettingRow label={t("settings.accent")} stacked>
            <div className="flex flex-wrap items-center gap-2">
              {ACCENTS.map((color) => (
                <button
                  key={color}
                  type="button"
                  aria-label={color}
                  onClick={() => update((s) => void (s.appearance.accent = color))}
                  className={cn(
                    "size-7 rounded-full ring-offset-2 ring-offset-transparent transition-transform hover:scale-110",
                    settings.appearance.accent.toLowerCase() === color && "ring-2 ring-fg",
                  )}
                  style={{ background: color }}
                />
              ))}
              <label className="ml-2 flex items-center gap-2 text-xs text-muted">
                <input
                  type="color"
                  className="lw-color"
                  value={settings.appearance.accent}
                  onChange={(event) => {
                    const color = event.target.value;
                    update((s) => void (s.appearance.accent = color));
                  }}
                />
                {t("settings.customAccent")}
              </label>
            </div>
          </SettingRow>
          <SettingRow label={t("settings.language")}>
            <Select
              value={settings.appearance.language}
              onChange={(event) => {
                const value = event.target.value;
                update((s) => void (s.appearance.language = value));
              }}
            >
              <option value="system">{t("language.system")}</option>
              {LANGUAGES.map((l) => (
                <option key={l.code} value={l.code}>
                  {l.label}
                </option>
              ))}
            </Select>
          </SettingRow>
          <SettingRow label={t("settings.reduceMotion")} hint={t("settings.reduceMotionHint")}>
            <Switch
              checked={settings.appearance.reduceMotion}
              onChange={(v) => update((s) => void (s.appearance.reduceMotion = v))}
            />
          </SettingRow>
        </Section>

        <Section id="startup" title={t("settings.startup")} icon={<Power size={14} />}>
          <SettingRow label={t("settings.launchWithWindows")} hint={t("settings.launchWithWindowsHint")}>
            <Switch
              checked={settings.startup.launchWithWindows}
              onChange={(v) => update((s) => void (s.startup.launchWithWindows = v))}
            />
          </SettingRow>
          <SettingRow label={t("settings.startMinimized")}>
            <Switch
              checked={settings.startup.startMinimized}
              onChange={(v) => update((s) => void (s.startup.startMinimized = v))}
            />
          </SettingRow>
          <SettingRow label={t("settings.restoreWallpaper")}>
            <Switch
              checked={settings.startup.restoreWallpaper}
              onChange={(v) => update((s) => void (s.startup.restoreWallpaper = v))}
            />
          </SettingRow>
          <SettingRow label={t("settings.minimizeToTray")} hint={t("settings.minimizeToTrayHint")}>
            <Switch
              checked={settings.startup.minimizeToTray}
              onChange={(v) => update((s) => void (s.startup.minimizeToTray = v))}
            />
          </SettingRow>
        </Section>

        <Section id="performance" title={t("settings.performance")} icon={<Gauge size={14} />}>
          <div className="grid grid-cols-2 gap-2 border-b border-line p-4 sm:grid-cols-5">
            {profiles.map((profile) => (
              <ProfileCard
                key={profile}
                active={settings.performance.profile === profile}
                title={t(`profile.${profile}` as MessageKey)}
                hint={
                  profile === "auto"
                    ? t("profile.autoHint", { profile: t(`profile.${system.recommendedProfile}` as MessageKey) })
                    : t(`profile.${profile}Hint` as MessageKey)
                }
                onClick={() => update((s) => void (s.performance.profile = profile))}
              />
            ))}
          </div>
          {settings.performance.profile === "custom" && (
            <>
              <SettingRow label={t("settings.fpsLimit")} hint={t("settings.fpsLimitHint")} stacked>
                <div className="flex items-center gap-3">
                  <Slider
                    value={custom.fps_limit}
                    min={0}
                    max={240}
                    step={5}
                    onChange={(v) => update((s) => void (s.performance.custom.fps_limit = v))}
                  />
                  <span className="w-24 text-right text-xs text-muted tabular-nums">
                    {custom.fps_limit === 0 ? t("settings.unlimited") : `${custom.fps_limit} fps`}
                  </span>
                </div>
              </SettingRow>
              <SettingRow label={t("settings.renderScale")} hint={t("settings.renderScaleHint")} stacked>
                <div className="flex items-center gap-3">
                  <Slider
                    value={custom.render_scale}
                    min={0.25}
                    max={1}
                    step={0.05}
                    onChange={(v) => update((s) => void (s.performance.custom.render_scale = v))}
                  />
                  <span className="w-24 text-right text-xs text-muted tabular-nums">
                    {Math.round(custom.render_scale * 100)}%
                  </span>
                </div>
              </SettingRow>
              <SettingRow label={t("settings.vram")} hint={t("settings.vramHint")} stacked>
                <div className="flex items-center gap-3">
                  <Slider
                    value={custom.vram_budget_mb}
                    min={64}
                    max={2048}
                    step={64}
                    onChange={(v) => update((s) => void (s.performance.custom.vram_budget_mb = v))}
                  />
                  <span className="w-24 text-right text-xs text-muted tabular-nums">
                    {t("common.mb", { value: custom.vram_budget_mb })}
                  </span>
                </div>
              </SettingRow>
              <SettingRow label={t("settings.vsync")}>
                <Switch
                  checked={custom.vsync}
                  onChange={(v) => update((s) => void (s.performance.custom.vsync = v))}
                />
              </SettingRow>
            </>
          )}
          <SettingRow label={t("settings.gpu")} hint={t("settings.gpuHint")}>
            <Select
              value={settings.performance.gpuPreference}
              onChange={(event) => {
                const value = event.target.value as GpuPreference;
                update((s) => void (s.performance.gpuPreference = value));
              }}
            >
              {(["auto", "high_performance", "power_saving"] as GpuPreference[]).map((g) => (
                <option key={g} value={g}>
                  {t(`gpu.${g}` as MessageKey)}
                </option>
              ))}
            </Select>
          </SettingRow>
          {snapshot?.adapter && (
            <SettingRow
              label={t("settings.adapter")}
              hint={`${snapshot.adapter.name} · ${t("common.mb", { value: snapshot.adapter.dedicatedVideoMemoryMb })}`}
            >
              <Cpu size={18} className="text-subtle" />
            </SettingRow>
          )}
        </Section>

        <Section id="playback" title={t("settings.playback")} icon={<Play size={14} />}>
          <SettingRow label={t("settings.defaultFit")} hint={t("settings.playbackHint")}>
            <Segmented
              size="sm"
              value={settings.playback.fit}
              options={(["fill", "fit", "stretch", "center"] as FitMode[]).map((value) => ({
                value,
                label: t(`fit.${value}` as MessageKey),
              }))}
              onChange={(fit) => update((s) => void (s.playback.fit = fit))}
            />
          </SettingRow>
          <SettingRow label={t("settings.defaultMuted")}>
            <Switch checked={settings.playback.muted} onChange={(v) => update((s) => void (s.playback.muted = v))} />
          </SettingRow>
          <SettingRow label={t("settings.defaultVolume")} disabled={settings.playback.muted}>
            <div className="flex w-56 items-center gap-3">
              <Slider
                value={settings.playback.volume}
                min={0}
                max={1}
                step={0.01}
                disabled={settings.playback.muted}
                onChange={(v) => update((s) => void (s.playback.volume = v))}
              />
              <span className="w-10 text-right text-xs text-muted tabular-nums">
                {Math.round(settings.playback.volume * 100)}%
              </span>
            </div>
          </SettingRow>
        </Section>

        <Section id="autopause" title={t("settings.autoPause")} icon={<PauseCircle size={14} />}>
          <div className="border-b border-line px-4 py-3 text-xs leading-relaxed text-muted">
            {t("settings.autoPauseHint")}
          </div>
          <SettingRow label={t("autopause.fullscreen")}>
            <Switch
              checked={settings.autoPause.fullscreen}
              onChange={(v) => update((s) => void (s.autoPause.fullscreen = v))}
            />
          </SettingRow>
          <SettingRow label={t("autopause.maximized")}>
            <Switch
              checked={settings.autoPause.maximized}
              onChange={(v) => update((s) => void (s.autoPause.maximized = v))}
            />
          </SettingRow>
          <SettingRow label={t("autopause.games")}>
            <Switch checked={settings.autoPause.games} onChange={(v) => update((s) => void (s.autoPause.games = v))} />
          </SettingRow>
          <SettingRow label={t("autopause.remoteDesktop")}>
            <Switch
              checked={settings.autoPause.remoteDesktop}
              onChange={(v) => update((s) => void (s.autoPause.remoteDesktop = v))}
            />
          </SettingRow>
          <SettingRow
            label={t("autopause.onBattery")}
            hint={hasBattery ? undefined : t("autopause.noBattery")}
            disabled={!hasBattery}
          >
            <Switch
              checked={settings.autoPause.onBattery}
              disabled={!hasBattery}
              onChange={(v) => update((s) => void (s.autoPause.onBattery = v))}
            />
          </SettingRow>
          <SettingRow label={t("autopause.batterySaver")} disabled={!hasBattery}>
            <Switch
              checked={settings.autoPause.batterySaver}
              disabled={!hasBattery}
              onChange={(v) => update((s) => void (s.autoPause.batterySaver = v))}
            />
          </SettingRow>
          <SettingRow label={t("autopause.lowBattery")} disabled={!hasBattery}>
            <div className="flex items-center gap-3">
              {settings.autoPause.lowBattery && hasBattery && (
                <div className="flex w-40 items-center gap-2">
                  <Slider
                    value={settings.autoPause.lowBatteryThreshold}
                    min={5}
                    max={50}
                    step={5}
                    label={t("autopause.threshold")}
                    onChange={(v) => update((s) => void (s.autoPause.lowBatteryThreshold = v))}
                  />
                  <span className="w-9 text-right text-xs text-muted tabular-nums">
                    {settings.autoPause.lowBatteryThreshold}%
                  </span>
                </div>
              )}
              <Switch
                checked={settings.autoPause.lowBattery}
                disabled={!hasBattery}
                onChange={(v) => update((s) => void (s.autoPause.lowBattery = v))}
              />
            </div>
          </SettingRow>
          <SettingRow label={t("autopause.gameList")} hint={t("autopause.gameListHint")} stacked>
            <GameList
              games={settings.autoPause.gameExecutables}
              onChange={(games) => update((s) => void (s.autoPause.gameExecutables = games))}
            />
          </SettingRow>
        </Section>

        <Section id="notifications" title={t("settings.notifications")} icon={<Bell size={14} />}>
          <SettingRow label={t("notify.enabled")}>
            <Switch
              checked={settings.notifications.enabled}
              onChange={(v) => update((s) => void (s.notifications.enabled = v))}
            />
          </SettingRow>
          {(["autoPause", "errors", "imports"] as const).map((key) => (
            <SettingRow key={key} label={t(`notify.${key}` as MessageKey)} disabled={!settings.notifications.enabled}>
              <Switch
                checked={settings.notifications[key]}
                disabled={!settings.notifications.enabled}
                onChange={(v) => update((s) => void (s.notifications[key] = v))}
              />
            </SettingRow>
          ))}
        </Section>

        <Section id="storage" title={t("settings.storage")} icon={<HardDrive size={14} />}>
          <SettingRow label={t("settings.storageDir")} hint={system.storageDir} stacked>
            <div className="flex gap-2">
              <Button icon={<FolderOpen size={15} />} onClick={() => void chooseStorage()}>
                {t("action.browse")}
              </Button>
              <Button variant="ghost" onClick={() => void api.openFolder("storage")}>
                {t("settings.openStorage")}
              </Button>
              {settings.library.storageDir && (
                <Button
                  variant="ghost"
                  icon={<RotateCcw size={14} />}
                  onClick={() => update((s) => void (s.library.storageDir = null))}
                >
                  {t("settings.default")}
                </Button>
              )}
            </div>
          </SettingRow>
          <SettingRow label={t("settings.copyOnImport")} hint={t("settings.copyOnImportHint")}>
            <Switch
              checked={settings.library.copyOnImport}
              onChange={(v) => update((s) => void (s.library.copyOnImport = v))}
            />
          </SettingRow>
        </Section>

        <Section id="cache" title={t("settings.cache")} icon={<Database size={14} />}>
          {cache && (
            <div className="border-b border-line p-4">
              <div className="flex h-2 overflow-hidden rounded-full bg-hover">
                {cache.total > 0 && (
                  <>
                    <div className="bg-accent" style={{ width: `${(cache.thumbnails / cache.total) * 100}%` }} />
                    <div className="bg-violet-500" style={{ width: `${(cache.webview / cache.total) * 100}%` }} />
                    <div className="bg-amber-500" style={{ width: `${(cache.logs / cache.total) * 100}%` }} />
                  </>
                )}
              </div>
              <div className="mt-3 grid grid-cols-2 gap-3 sm:grid-cols-4">
                {(
                  [
                    ["thumbnails", "bg-accent"],
                    ["webview", "bg-violet-500"],
                    ["logs", "bg-amber-500"],
                  ] as const
                ).map(([key, color]) => (
                  <div key={key}>
                    <div className="flex items-center gap-1.5 text-[11px] text-muted">
                      <span className={cn("size-2 rounded-full", color)} />
                      {t(`cache.${key}` as MessageKey)}
                    </div>
                    <div className="mt-0.5 flex items-center gap-2">
                      <span className="text-sm font-medium text-fg tabular-nums">
                        {formatBytes(cache[key], language)}
                      </span>
                      <button
                        type="button"
                        onClick={() => void clearCache(key)}
                        className="rounded px-1 text-[11px] font-medium text-accent hover:bg-hover"
                      >
                        {t("cache.clear")}
                      </button>
                    </div>
                  </div>
                ))}
                <div>
                  <div className="text-[11px] text-muted">{t("cache.total")}</div>
                  <div className="mt-0.5 text-sm font-semibold text-fg tabular-nums">
                    {formatBytes(cache.total, language)}
                  </div>
                </div>
              </div>
            </div>
          )}
          <SettingRow label={t("cache.limit")} hint={t("cache.limitHint")} stacked>
            <div className="flex items-center gap-3">
              <Slider
                value={settings.cache.maxSizeMb}
                min={64}
                max={4096}
                step={64}
                onChange={(v) => update((s) => void (s.cache.maxSizeMb = v))}
              />
              <span className="w-20 text-right text-xs text-muted tabular-nums">
                {t("common.mb", { value: settings.cache.maxSizeMb })}
              </span>
            </div>
          </SettingRow>
          <SettingRow label={t("cache.thumbWidth")}>
            <Segmented
              size="sm"
              value={String(settings.cache.thumbnailWidth)}
              options={["320", "480", "640"].map((value) => ({ value, label: `${value} px` }))}
              onChange={(value) => update((s) => void (s.cache.thumbnailWidth = Number(value)))}
            />
          </SettingRow>
        </Section>

        <Section id="renderer" title={t("settings.rendering")} icon={<Monitor size={14} />}>
          <SettingRow
            label={t("settings.rendererStatus")}
            hint={renderer ? (renderer.state === "failed" ? renderer.message : t(`status.${renderer.state}` as MessageKey)) : undefined}
          >
            <div className="flex gap-2">
              <Button icon={<RotateCcw size={14} />} onClick={() => void api.restartRenderer()}>
                {t("settings.restartRenderer")}
              </Button>
              <Button variant="ghost" onClick={() => void api.openFolder("logs")}>
                {t("settings.openLogs")}
              </Button>
            </div>
          </SettingRow>
        </Section>

        <Section id="about" title={t("settings.about")} icon={<Info size={14} />}>
          <div className="flex items-center gap-4 p-4">
            <img src={logo} alt="" className="size-12" />
            <div className="min-w-0 flex-1">
              <div className="font-display text-base font-semibold text-fg">LiveWall</div>
              <div className="text-xs text-muted">
                {t("about.version", { version: system.version })}
                {system.portable && ` · ${t("about.portable")}`}
                {" · "}
                {t("about.windows", { build: system.windowsBuild })}
              </div>
            </div>
            <Button variant="ghost" onClick={() => void api.openFolder("data")}>
              {t("settings.openData")}
            </Button>
          </div>
          <div className="border-t border-line px-4 py-3 text-xs leading-relaxed text-muted">{t("about.privacy")}</div>
          <div className="flex justify-end border-t border-line px-4 py-3">
            <Button variant="danger" icon={<Power size={14} />} onClick={() => void api.exitApp()}>
              {t("about.exit")}
            </Button>
          </div>
        </Section>
      </div>
    </div>
  );
}
