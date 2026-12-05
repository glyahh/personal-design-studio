import { motion } from "motion/react";
import { useEffect, useState } from "react";
import { AssetSpecimenCover } from "@/components/studio/AssetSpecimenCover";
import type { CatalogItem } from "@/features/gallery/catalog";
import { loadCover } from "@/features/gallery/preview";
import { cn } from "@/lib/utils";

interface AssetCoverProps {
  item: CatalogItem;
  displayName: string;
  index: number;
  large?: boolean;
}

export function AssetCover({
  item,
  displayName,
  index,
  large = false,
}: AssetCoverProps) {
  const cacheKey = item.version
    ? `${item.version.path}@${item.version.commitSha}`
    : null;
  const [coverUrl, setCoverUrl] = useState<string | null>(null);

  useEffect(() => {
    if (!cacheKey) {
      setCoverUrl(null);
      return;
    }
    let active = true;
    void loadCover(item.id, cacheKey).then((url) => {
      if (active) setCoverUrl(url);
    });
    return () => {
      active = false;
    };
  }, [item.id, cacheKey]);

  if (coverUrl) {
    return (
      <div className={cn("asset-real-cover", large && "is-large")}>
        <motion.img
          src={coverUrl}
          alt={displayName}
          draggable={false}
          initial={{ opacity: 0, scale: 1.02 }}
          animate={{ opacity: 1, scale: 1 }}
          transition={{ duration: 0.24, ease: [0.22, 1, 0.36, 1] }}
        />
      </div>
    );
  }

  return (
    <AssetSpecimenCover
      item={{ ...item, name: displayName }}
      index={index}
      large={large}
    />
  );
}
