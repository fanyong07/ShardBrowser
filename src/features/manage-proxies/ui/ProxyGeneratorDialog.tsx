import { useEffect, useMemo, useRef, useState } from "react";
import { Button, Modal, Switch } from "@proxyshard/shardx-ui-kit";
import { settingsGet, type Settings } from "../../../entities/settings";
import { proxyBulkSave, useProxy } from "../../../entities/proxy";
import { useLang, useT } from "../../../shared/i18n";
import { storeBus } from "../../../shared/lib/storeBus";
import { useNav } from "../../../shared/model/navigation";
import { toast } from "../../../shared/model/toast";
import { Field } from "../../../shared/ui/Field";
import { NumField } from "../../../shared/ui/NumField";
import { SelectField } from "../../../shared/ui/SelectField";
import {
  buildGeneratedProxies,
  defaultGatewayOf,
  gatewayOptions,
  hasProviderCredentials,
  type KookeeyCountry,
  type KookeeySessionMode,
  type ProxyProviderId,
  type ResiCitiesMap,
  type ResiCountry,
} from "../lib/providers";

export function ProxyGeneratorDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const t = useT();
  const lang = useLang((st) => st.lang);
  const openSettings = useNav((st) => st.openSettings);
  const reloadProxies = useProxy((st) => st.reload);

  const [settings, setSettings] = useState<Settings | null>(null);
  const [provider, setProvider] = useState<ProxyProviderId>("kookeey");
  const [gateway, setGateway] = useState("");
  const [country, setCountry] = useState("");
  const [region, setRegion] = useState("");
  const [city, setCity] = useState("");
  const [namePrefix, setNamePrefix] = useState("");
  const [count, setCount] = useState(5);
  const [kookeeyMode, setKookeeyMode] = useState<KookeeySessionMode>("sticky");
  const [kookeeyLifetime, setKookeeyLifetime] = useState(false);
  const [kookeeyInterval, setKookeeyInterval] = useState(30);
  const [kookeeyUnit, setKookeeyUnit] = useState<"m" | "h">("m");
  const [resiSticky, setResiSticky] = useState(true);
  const [resiMinutes, setResiMinutes] = useState(30);
  const [busy, setBusy] = useState(false);

  const [kookeeyGeo, setKookeeyGeo] = useState<KookeeyCountry[] | null>(null);
  const [cliproxyGeo, setCliproxyGeo] = useState<ResiCountry[] | null>(null);
  const [proxy1024Geo, setProxy1024Geo] = useState<ResiCountry[] | null>(null);
  const [resiCities, setResiCities] = useState<ResiCitiesMap | null>(null);
  const prevProvider = useRef<ProxyProviderId>(provider);

  useEffect(() => {
    if (!open) return;
    let alive = true;
    settingsGet()
      .then((s) => {
        if (!alive) return;
        setSettings(s);
        setGateway((cur) => cur || defaultGatewayOf(provider, s));
      })
      .catch(() => {});
    return () => { alive = false; };
  }, [open, provider]);

  useEffect(() => {
    if (prevProvider.current === provider) return;
    prevProvider.current = provider;
    setCountry("");
    setRegion("");
    setCity("");
    setGateway(defaultGatewayOf(provider, settings));
  }, [provider, settings]);

  useEffect(() => {
    if (!open) return;
    if (provider === "kookeey" && !kookeeyGeo) {
      void import("../data/kookeey-geo.json").then((m) => setKookeeyGeo(m.default as KookeeyCountry[])).catch(() => {});
    }
    if (provider === "cliproxy") {
      if (!cliproxyGeo) void import("../data/cliproxy-geo.json").then((m) => setCliproxyGeo(m.default as ResiCountry[])).catch(() => {});
      if (!resiCities) void import("../data/cliproxy-cities.json").then((m) => setResiCities(m.default as ResiCitiesMap)).catch(() => {});
    }
    if (provider === "proxy1024") {
      if (!proxy1024Geo) void import("../data/proxy1024-geo.json").then((m) => setProxy1024Geo(m.default as ResiCountry[])).catch(() => {});
      if (!resiCities) void import("../data/cliproxy-cities.json").then((m) => setResiCities(m.default as ResiCitiesMap)).catch(() => {});
    }
  }, [open, provider, kookeeyGeo, cliproxyGeo, proxy1024Geo, resiCities]);

  const regionNames = useMemo(() => {
    try {
      return new Intl.DisplayNames([lang === "zh" ? "zh-CN" : lang === "ru" ? "ru" : "en"], { type: "region" });
    } catch {
      return null;
    }
  }, [lang]);

  const hasCreds = hasProviderCredentials(provider, settings);
  const geoReady = provider === "kookeey" ? kookeeyGeo !== null : provider === "cliproxy" ? cliproxyGeo !== null : proxy1024Geo !== null;

  const countryOptions = useMemo(() => {
    if (provider === "kookeey") {
      return (kookeeyGeo ?? []).map((c) => {
        let display = c.name;
        try { display = regionNames?.of(c.code) ?? c.name; } catch { /* keep raw */ }
        return { value: c.code, label: `${c.code} - ${display}` };
      });
    }
    const list = provider === "proxy1024" ? proxy1024Geo : cliproxyGeo;
    return (list ?? []).map((c) => ({
      value: c.code,
      label: lang === "zh" && c.zh ? `${c.zh} (${c.code})` : `${c.en} (${c.code})`,
    }));
  }, [provider, kookeeyGeo, cliproxyGeo, proxy1024Geo, regionNames, lang]);

  const regionOptions = useMemo(() => {
    const any = [{ value: "", label: t("proxyGenerator.anyRegion") }];
    if (!country) return any;
    if (provider === "kookeey") {
      const found = (kookeeyGeo ?? []).find((c) => c.code === country);
      return [...any, ...(found?.regions ?? []).map((r) => ({ value: r.code, label: r.name }))];
    }
    const list = provider === "proxy1024" ? proxy1024Geo : cliproxyGeo;
    const found = (list ?? []).find((c) => c.code === country);
    return [...any, ...(found?.states ?? []).map((st) => ({ value: st, label: st }))];
  }, [provider, country, kookeeyGeo, cliproxyGeo, proxy1024Geo, t]);

  const cityOptions = useMemo(() => {
    const any = [{ value: "", label: t("proxyGenerator.anyCity") }];
    if (!country) return any;
    if (provider === "kookeey") {
      const c = (kookeeyGeo ?? []).find((x) => x.code === country);
      const r = c?.regions.find((x) => x.code === region);
      return [...any, ...(r?.cities ?? []).map((ci) => ({ value: ci.code, label: ci.name }))];
    }
    const map = resiCities?.[country];
    const list = map ? (map[region] ?? map[""] ?? []) : [];
    return [...any, ...list.map((ci) => ({ value: ci, label: ci }))];
  }, [provider, country, region, kookeeyGeo, resiCities, t]);

  const gwOpts = useMemo(
    () => gatewayOptions(provider, defaultGatewayOf(provider, settings), lang),
    [provider, settings, lang],
  );

  const isRotating = provider === "kookeey" ? kookeeyMode === "rotating" : !resiSticky;

  const generate = async () => {
    if (!settings) return;
    if (!hasCreds) {
      toast.err(t("proxyGenerator.noCredentials"));
      return;
    }
    if (!country) {
      toast.err(t("proxyGenerator.countryRequired"));
      return;
    }
    setBusy(true);
    try {
      const entries = buildGeneratedProxies({
        provider,
        settings,
        gateway: gateway || defaultGatewayOf(provider, settings),
        country,
        region,
        city,
        namePrefix,
        count,
        kookeeyMode,
        kookeeyLifetime,
        kookeeyMinutes: kookeeyUnit === "h" ? kookeeyInterval * 60 : kookeeyInterval,
        resiSticky,
        resiMinutes,
      });
      const added = await proxyBulkSave(entries);
      await reloadProxies();
      storeBus.emit("proxies", "proxies");
      toast.ok(added === 1 ? t("proxyGenerator.generatedOne") : t("proxyGenerator.generatedMany", { n: added }));
      onClose();
    } catch (e) {
      toast.fail({ title: t("proxyGenerator.generateFailed"), detail: e });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={t("proxyGenerator.title")}
      size="md"
      footer={
        <div className="flex items-center justify-end gap-2">
          <Button variant="neutral" mode="stroke" size="xsmall" onClick={onClose}>
            {t("confirm.cancel")}
          </Button>
          <Button
            variant="primary"
            mode="filled"
            size="xsmall"
            disabled={!hasCreds || !country || busy}
            isLoading={busy}
            onClick={() => void generate()}
          >
            {t("proxyGenerator.generate")}
          </Button>
        </div>
      }
    >
      <div className="flex flex-col gap-3">
        <div className="grid grid-cols-2 gap-3">
          <SelectField<ProxyProviderId>
            label={t("proxyGenerator.providerLabel")}
            value={provider}
            onChange={setProvider}
            options={[
              { value: "kookeey", label: t("proxyGenerator.providerKookeey") },
              { value: "cliproxy", label: t("proxyGenerator.providerCliproxy") },
              { value: "proxy1024", label: t("proxyGenerator.provider1024") },
            ]}
          />
          <SelectField
            label={t("proxyGenerator.gatewayLabel")}
            value={gateway || defaultGatewayOf(provider, settings)}
            onChange={setGateway}
            options={gwOpts}
          />
        </div>

        {settings && !hasCreds && (
          <div className="flex items-center justify-between gap-2 rounded-control bg-warning-tint px-3 py-2 text-secondary text-text-strong-950">
            <span>{t("proxyGenerator.noCredentials")}</span>
            <Button
              variant="neutral"
              mode="stroke"
              size="3xsmall"
              onClick={() => {
                onClose();
                void openSettings("plus");
              }}
            >
              {t("proxyGenerator.openSettings")}
            </Button>
          </div>
        )}

        <SelectField
          label={t("proxyGenerator.countryLabel")}
          value={country}
          onChange={(v) => { setCountry(v); setRegion(""); setCity(""); }}
          options={countryOptions}
          isSearchable
          placeholder={geoReady ? t("proxyGenerator.pickCountry") : t("proxyGenerator.geoLoading")}
          searchPlaceholder={t("proxyGenerator.searchPlaceholder")}
          disabled={!geoReady}
        />

        <div className="grid grid-cols-2 gap-3">
          <SelectField
            label={t("proxyGenerator.regionLabel")}
            value={region}
            onChange={(v) => { setRegion(v); setCity(""); }}
            options={regionOptions}
            isSearchable
            searchPlaceholder={t("proxyGenerator.searchPlaceholder")}
            disabled={!country}
          />
          <SelectField
            label={t("proxyGenerator.cityLabel")}
            value={city}
            onChange={setCity}
            options={cityOptions}
            isSearchable
            searchPlaceholder={t("proxyGenerator.searchPlaceholder")}
            disabled={!country || (provider === "kookeey" && !region)}
          />
        </div>

        {provider === "kookeey" ? (
          <div className="flex flex-col gap-3">
            <div className="grid grid-cols-2 gap-3">
              <SelectField<KookeeySessionMode>
                label={t("proxyGenerator.sessionLabel")}
                value={kookeeyMode}
                onChange={setKookeeyMode}
                options={[
                  { value: "sticky", label: t("proxyGenerator.sessionSticky") },
                  { value: "rotating", label: t("proxyGenerator.sessionRotating") },
                  { value: "timed", label: t("proxyGenerator.sessionTimed") },
                ]}
              />
              {!isRotating && (
                <NumField
                  label={t("proxyGenerator.countLabel")}
                  value={count}
                  min={1}
                  max={100}
                  onChange={setCount}
                />
              )}
            </div>
            {kookeeyMode === "sticky" && (
              <div className="flex items-center justify-between">
                <span className="text-secondary text-text-sub-600">{t("proxyGenerator.lifetimeLabel")}</span>
                <Switch checked={kookeeyLifetime} onChange={setKookeeyLifetime} />
              </div>
            )}
            {(kookeeyMode === "timed" || (kookeeyMode === "sticky" && kookeeyLifetime)) && (
              <div className="grid grid-cols-2 gap-3">
                <NumField
                  label={t("proxyGenerator.intervalLabel")}
                  value={kookeeyInterval}
                  min={1}
                  max={kookeeyUnit === "h" ? 24 : 1440}
                  onChange={setKookeeyInterval}
                />
                <SelectField<"m" | "h">
                  label={t("proxyGenerator.unitLabel")}
                  value={kookeeyUnit}
                  onChange={setKookeeyUnit}
                  options={[
                    { value: "m", label: t("proxyGenerator.unitMinutes") },
                    { value: "h", label: t("proxyGenerator.unitHours") },
                  ]}
                />
              </div>
            )}
          </div>
        ) : (
          <div className="grid grid-cols-2 gap-3">
            <SelectField<string>
              label={t("proxyGenerator.sessionLabel")}
              value={resiSticky ? "sticky" : "rotating"}
              onChange={(v) => setResiSticky(v === "sticky")}
              options={[
                { value: "sticky", label: t("proxyGenerator.sessionSticky") },
                { value: "rotating", label: t("proxyGenerator.sessionRotating") },
              ]}
            />
            {resiSticky && (
              <NumField
                label={t("proxyGenerator.durationMinutesLabel")}
                value={resiMinutes}
                min={1}
                max={120}
                onChange={setResiMinutes}
              />
            )}
          </div>
        )}

        <div className="grid grid-cols-2 gap-3">
          <Field
            label={t("proxyGenerator.namePrefixLabel")}
            value={namePrefix}
            onChange={setNamePrefix}
            placeholder={t("proxyGenerator.namePrefixPlaceholder")}
          />
          {provider !== "kookeey" && resiSticky && (
            <NumField
              label={t("proxyGenerator.countLabel")}
              value={count}
              min={1}
              max={100}
              onChange={setCount}
            />
          )}
        </div>

        {isRotating && (
          <p className="m-0 text-secondary text-text-soft-400">
            {t("proxyGenerator.rotatingHint")}
          </p>
        )}
      </div>
    </Modal>
  );
}
