import type { CatalogItem } from "@/features/gallery/catalog";
import { cn } from "@/lib/utils";

interface AssetSpecimenCoverProps {
  item: CatalogItem;
  index: number;
  large?: boolean;
}

function stableHash(seed: string) {
  let hash = 2166136261;
  for (let i = 0; i < seed.length; i++) {
    hash ^= seed.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return hash >>> 0;
}

function shortTitle(name: string) {
  return name.split("|")[0]?.trim() || name;
}

function sourceBadge(name: string) {
  const parts = name.split("|");
  return parts.length > 1 ? parts[1]!.trim() : "";
}

export function AssetSpecimenCover({
  item,
  index,
  large = false,
}: AssetSpecimenCoverProps) {
  const hash = stableHash(`${item.id}:${item.name}`);
  const tone = hash % 4;
  const variant = hash % 6;
  const numeral = String(index + 1).padStart(2, "0");
  const title = shortTitle(item.name);
  const origin = sourceBadge(item.name) || item.technology[0] || item.kind;
  const monogram = title.replace(/[^A-Za-z0-9\u4e00-\u9fa5]/g, "").slice(0, 2).toUpperCase() || "DS";
  const techs = item.technology.slice(0, 3);

  return (
    <div
      className={cn(
        "specimen-cover",
        `specimen-tone-${tone}`,
        large && "is-large",
      )}
      aria-hidden="true"
    >
      <div className="specimen-grid-lines" />

      {variant === 0 && (
        <div className="specimen-layout-type">
          <span className="specimen-aa">{monogram}</span>
          <div className="specimen-weights">
            <span>{title.slice(0, 14)}</span>
            <span>{item.kind}</span>
            {techs.map((t) => (
              <span key={t}>{t}</span>
            ))}
          </div>
        </div>
      )}

      {variant === 1 && (
        <div className="specimen-layout-components">
          <span className="specimen-pill is-solid">
            <span>{title.slice(0, 14)}</span>
            <span>→</span>
          </span>
          <span className="specimen-pill is-subtle">
            <span>{techs[0] ?? item.kind}</span>
            <span>→</span>
          </span>
          <span className="specimen-pill is-outline">
            <span>{origin.slice(0, 14)}</span>
            <span>→</span>
          </span>
        </div>
      )}

      {variant === 2 && (
        <div className="specimen-layout-motion">
          <span className="specimen-arc arc-1" />
          <span className="specimen-arc arc-2" />
          <span className="specimen-arc arc-3" />
          <span className="specimen-motion-tag">{title.slice(0, 12)}</span>
        </div>
      )}

      {variant === 3 && (
        <div className="specimen-layout-page">
          <div className="specimen-page-bar">
            <span />
            <span />
          </div>
          <div className="specimen-page-body">
            <div className="specimen-page-nav">
              <span />
              <span />
              <span />
            </div>
            <div className="specimen-page-canvas">
              <div className="specimen-page-lead">{title.slice(0, 12)}</div>
              <div className="specimen-page-cols">
                <span />
                <span />
              </div>
            </div>
          </div>
        </div>
      )}

      {variant === 4 && (
        <div className="specimen-layout-fx">
          <div className="specimen-fx-plate">
            <span className="specimen-fx-word">{title.slice(0, 12)}</span>
          </div>
          <div className="specimen-fx-accent">{numeral}</div>
        </div>
      )}

      {variant === 5 && (
        <div className="specimen-layout-editorial">
          <span className="specimen-editorial-index">{numeral}</span>
          <span className="specimen-editorial-mark">{monogram}</span>
        </div>
      )}

      <span className="specimen-corner-code">{origin}</span>
    </div>
  );
}
