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
  canLoad: boolean;
}

export function AssetCover({ item, displayName, index, large = false, canLoad }: AssetCoverProps) {
  const versionKey = canLoad && !item.cover ? item.versionKey : null;
  const [cover, setCover] = useState<{ versionKey: string; url: string } | null>(null);

  useEffect(() => {
    if (!versionKey) return;
    let active = true;
    void loadCover(item.id, versionKey).then((url) => {
      if (active && url) setCover({ versionKey, url });
    });
    return () => {
      active = false;
    };
  }, [item.id, versionKey]);

  if (item.cover)
    return (
      <div className={cn("asset-real-cover", large && "is-large")}>
        <img src={item.cover} alt={displayName} draggable={false} />
      </div>
    );
  if (cover && cover.versionKey === versionKey) {
    return (
      <div className={cn("asset-real-cover", large && "is-large")}>
        <motion.img
          src={cover.url}
          onLoad={(e) => {
            const image = e.currentTarget;
            if (image.naturalWidth > image.naturalHeight) image.style.objectPosition = "center top";
          }}
          alt={displayName}
          draggable={false}
          initial={{ opacity: 0, scale: 1.02 }}
          animate={{ opacity: 1, scale: 1 }}
          transition={{ duration: 0.24, ease: [0.22, 1, 0.36, 1] }}
        />
      </div>
    );
  }

  return <AssetSpecimenCover item={{ ...item, name: displayName }} index={index} large={large} />;
}
