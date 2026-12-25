import { Button } from "@proxyshard/shardx-ui-kit";
import { NewProxyButton, ProxiesMoreMenu, ProxyDisplayMenu, ProxyFilterBar } from "../../features/manage-proxies";
import { RegenerateIcon } from "../../shared/icons";
import { useT } from "../../shared/i18n";

/// Filters and Display act on rows; with none they are noise (LAYOUT-20).
/// Then one `…` menu and one filled primary (F4).
export function ProxyToolbar({ empty = false, onGenerate }: { empty?: boolean; onGenerate?: () => void }) {
  const t = useT();
  return (
    <div className="flex items-center flex-none gap-2">
      {!empty && <ProxyFilterBar />}
      {!empty && <ProxyDisplayMenu />}
      <ProxiesMoreMenu />
      {onGenerate && (
        <Button
          variant="neutral"
          mode="stroke"
          size="xsmall"
          leftIcon={<RegenerateIcon className="size-3.5" />}
          onClick={onGenerate}
        >
          {t("proxyGenerator.toolbarButton")}
        </Button>
      )}
      <NewProxyButton />
    </div>
  );
}
