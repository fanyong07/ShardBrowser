import { useCallback, useEffect, useState } from "react";
import { Button, Checkbox, Input, Switch } from "@proxyshard/shardx-ui-kit";
import { systemProxyInfo, type SystemProxyInfo } from "../../../entities/settings";
import { gatewayOptions, normalizeOsPool } from "../../../features/manage-proxies/lib/providers";
import { useLang, useT } from "../../../shared/i18n";
import { RefreshIcon } from "../../../shared/icons";
import { SelectField } from "../../../shared/ui/SelectField";
import { SettingRow, SettingsGroup, type SettingsProps } from "../SettingRow";

const OS_CHOICES = ["macOS", "Windows", "Linux"] as const;

export function PlusSection({ s, setS }: SettingsProps) {
  const t = useT();
  const lang = useLang((st) => st.lang);
  const [sysProxy, setSysProxy] = useState<SystemProxyInfo | null | undefined>(undefined);
  const [checking, setChecking] = useState(false);

  const refreshSysProxy = useCallback(() => {
    setChecking(true);
    systemProxyInfo()
      .then((info) => setSysProxy(info))
      .catch(() => setSysProxy(null))
      .finally(() => setChecking(false));
  }, []);

  useEffect(() => {
    refreshSysProxy();
  }, [refreshSysProxy]);

  const pool = normalizeOsPool(s.random_os_pool);
  const toggleOs = (os: string) => {
    const has = pool.includes(os);
    if (has && pool.length <= 1) return;
    const next = has ? pool.filter((x) => x !== os) : [...pool, os];
    setS({ ...s, random_os_pool: next });
  };

  return (
    <>
      <SettingsGroup title={t("plusSettings.chainGroup")} help={t("plusSettings.chainGroupHelp")}>
        <SettingRow
          id="chain-via-system-proxy"
          title={t("plusSettings.chainEnableTitle")}
          help={t("plusSettings.chainEnableHelp")}
          control={({ labelId, helpId }) => (
            <Switch
              aria-labelledby={labelId}
              aria-describedby={helpId}
              checked={s.chain_via_system_proxy ?? false}
              onChange={(on) => setS({ ...s, chain_via_system_proxy: on })}
            />
          )}
        />
        <SettingRow
          id="system-proxy-detected"
          title={t("plusSettings.chainDetectedTitle")}
          help={
            sysProxy === undefined
              ? t("plusSettings.chainDetecting")
              : sysProxy
                ? t("plusSettings.chainDetectedValue", { url: sysProxy.url })
                : t("plusSettings.chainNone")
          }
          control={() => (
            <Button
              variant="neutral"
              mode="stroke"
              size="3xsmall"
              leftIcon={<RefreshIcon className="size-3.5" />}
              isLoading={checking}
              onClick={refreshSysProxy}
            >
              {t("plusSettings.chainRefresh")}
            </Button>
          )}
        />
      </SettingsGroup>

      <SettingsGroup title={t("plusSettings.profileGroup")}>
        <SettingRow
          id="prelaunch-proxy-check"
          title={t("plusSettings.prelaunchTitle")}
          help={t("plusSettings.prelaunchHelp")}
          control={({ labelId, helpId }) => (
            <Switch
              aria-labelledby={labelId}
              aria-describedby={helpId}
              checked={s.prelaunch_proxy_check ?? false}
              onChange={(on) => setS({ ...s, prelaunch_proxy_check: on })}
            />
          )}
        />
        <SettingRow
          id="random-os-pool"
          title={t("plusSettings.randomOsTitle")}
          help={t("plusSettings.randomOsHelp")}
          below={
            <div className="flex flex-wrap items-center gap-4">
              {OS_CHOICES.map((os) => (
                <Checkbox
                  key={os}
                  checked={pool.includes(os)}
                  label={os}
                  onChange={() => toggleOs(os)}
                />
              ))}
            </div>
          }
        />
      </SettingsGroup>

      <SettingsGroup title={t("plusSettings.kookeeyGroup")} help={t("plusSettings.kookeeyHelp")}>
        <SettingRow
          id="kookeey-uid"
          title={t("plusSettings.kookeeyUid")}
          control={({ labelId }) => (
            <div className="w-[240px]">
              <Input
                aria-labelledby={labelId}
                inputSize="xsmall"
                className="mono"
                value={s.kookeey_uid ?? ""}
                onChange={(e) => setS({ ...s, kookeey_uid: e.target.value })}
              />
            </div>
          )}
        />
        <SettingRow
          id="kookeey-secuser"
          title={t("plusSettings.kookeeySecuser")}
          control={({ labelId }) => (
            <div className="w-[240px]">
              <Input
                aria-labelledby={labelId}
                inputSize="xsmall"
                className="mono"
                value={s.kookeey_secuser ?? ""}
                onChange={(e) => setS({ ...s, kookeey_secuser: e.target.value })}
              />
            </div>
          )}
        />
        <SettingRow
          id="kookeey-secpass"
          title={t("plusSettings.kookeeySecpass")}
          control={({ labelId }) => (
            <div className="w-[240px]">
              <Input
                aria-labelledby={labelId}
                inputSize="xsmall"
                type="password"
                secret
                value={s.kookeey_secpass ?? ""}
                onChange={(e) => setS({ ...s, kookeey_secpass: e.target.value })}
              />
            </div>
          )}
        />
        <SettingRow
          id="kookeey-gateway"
          title={t("plusSettings.gateway")}
          control={({ labelId }) => (
            <div className="w-[280px]">
              <SelectField
                aria-labelledby={labelId}
                value={s.kookeey_gateway || "gate.kookeey.info:1000"}
                onChange={(v) => setS({ ...s, kookeey_gateway: v })}
                options={gatewayOptions("kookeey", s.kookeey_gateway ?? "", lang)}
              />
            </div>
          )}
        />
      </SettingsGroup>

      <SettingsGroup title={t("plusSettings.cliproxyGroup")} help={t("plusSettings.cliproxyHelp")}>
        <SettingRow
          id="cliproxy-username"
          title={t("plusSettings.username")}
          control={({ labelId }) => (
            <div className="w-[240px]">
              <Input
                aria-labelledby={labelId}
                inputSize="xsmall"
                className="mono"
                value={s.cliproxy_username ?? ""}
                onChange={(e) => setS({ ...s, cliproxy_username: e.target.value })}
              />
            </div>
          )}
        />
        <SettingRow
          id="cliproxy-password"
          title={t("plusSettings.password")}
          control={({ labelId }) => (
            <div className="w-[240px]">
              <Input
                aria-labelledby={labelId}
                inputSize="xsmall"
                type="password"
                secret
                value={s.cliproxy_password ?? ""}
                onChange={(e) => setS({ ...s, cliproxy_password: e.target.value })}
              />
            </div>
          )}
        />
        <SettingRow
          id="cliproxy-gateway"
          title={t("plusSettings.gateway")}
          control={({ labelId }) => (
            <div className="w-[280px]">
              <SelectField
                aria-labelledby={labelId}
                value={s.cliproxy_gateway || "us.cliproxy.io:3010"}
                onChange={(v) => setS({ ...s, cliproxy_gateway: v })}
                options={gatewayOptions("cliproxy", s.cliproxy_gateway ?? "", lang)}
              />
            </div>
          )}
        />
      </SettingsGroup>

      <SettingsGroup title={t("plusSettings.proxy1024Group")} help={t("plusSettings.proxy1024Help")}>
        <SettingRow
          id="proxy1024-username"
          title={t("plusSettings.username")}
          control={({ labelId }) => (
            <div className="w-[240px]">
              <Input
                aria-labelledby={labelId}
                inputSize="xsmall"
                className="mono"
                value={s.proxy1024_username ?? ""}
                onChange={(e) => setS({ ...s, proxy1024_username: e.target.value })}
              />
            </div>
          )}
        />
        <SettingRow
          id="proxy1024-password"
          title={t("plusSettings.password")}
          control={({ labelId }) => (
            <div className="w-[240px]">
              <Input
                aria-labelledby={labelId}
                inputSize="xsmall"
                type="password"
                secret
                value={s.proxy1024_password ?? ""}
                onChange={(e) => setS({ ...s, proxy1024_password: e.target.value })}
              />
            </div>
          )}
        />
        <SettingRow
          id="proxy1024-gateway"
          title={t("plusSettings.gateway")}
          control={({ labelId }) => (
            <div className="w-[280px]">
              <SelectField
                aria-labelledby={labelId}
                value={s.proxy1024_gateway || "us.1024proxy.io:3000"}
                onChange={(v) => setS({ ...s, proxy1024_gateway: v })}
                options={gatewayOptions("proxy1024", s.proxy1024_gateway ?? "", lang)}
              />
            </div>
          )}
        />
      </SettingsGroup>
    </>
  );
}
