import {
  Blend,
  Box,
  Check,
  Cloud,
  CloudOff,
  Columns2,
  FileText,
  Folder,
  LayoutGrid,
  Layers,
  List,
  Pencil,
  Play,
  Search,
  Square,
  Star,
  X,
} from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
} from "react";
import { AssetCover } from "@/components/studio/AssetCover";
import {
  buildAgentInstruction,
  copyText,
  PreviewFrame,
  PreviewWorkbench,
} from "@/components/studio/PreviewWorkbench";
import {
  StudioContextMenu,
  type ContextMenuState,
} from "@/components/studio/StudioContextMenu";
import { StudioHome } from "@/components/studio/StudioHome";
import { StudioSelect } from "@/components/studio/StudioSelect";
import { WindowTitlebar } from "@/components/studio/WindowTitlebar";
import { GlyphBackground } from "@/components/ui/backgrounds-glyph";
import { cn } from "@/lib/utils";
import { useCatalog, type CatalogItem } from "./catalog";
import {
  assetErrorMessage,
  loadCustomNames,
  preparePreview,
  readAssetDetails,
  saveCustomName,
  usePreviewPlayback,
  type AssetRef,
  type AssetVariant,
  type PreviewIntent,
  type PreviewState,
} from "./preview";

const categories = [
  { id: "all", label: "全部素材", Icon: LayoutGrid },
  { id: "motion", label: "动效", Icon: Play },
  { id: "component", label: "组件", Icon: Layers },
  { id: "page", label: "页面", Icon: FileText },
  { id: "system", label: "设计系统", Icon: Box },
  { id: "effects", label: "视觉特效", Icon: Blend },
  { id: "favorites", label: "收藏", Icon: Star },
  { id: "external", label: "外部资源库", Icon: Folder },
] as const;

type Category = (typeof categories)[number];
type ViewMode = "grid" | "split" | "list";
type SortMode = "recent" | "name" | "rating";
type TierFilter = "all" | "official" | "candidate";

const HOVER_PREPARE_MS = 200;
const HOVER_PLAY_MS = 1100;
const STARTUP_PREVIEW_COUNT = 2;
const REDUCED_MOTION_QUERY = "(prefers-reduced-motion: reduce)";

const SPRING_BOUNCY = {
  type: "spring" as const,
  stiffness: 500,
  damping: 26,
  mass: 0.7,
};

function belongsToCategory(item: CatalogItem, category: Category) {
  switch (category.id) {
    case "external":
      return item.kind === category.label;
    case "all":
      return item.kind !== "外部资源库";
    case "favorites":
      return item.favorite;
    default:
      return item.kind === category.label;
  }
}

function isOfficial(item: CatalogItem) {
  return (
    item.status === "已验证" &&
    item.version !== null &&
    item.kind !== "外部资源库"
  );
}

function canPreviewItem(item: CatalogItem) {
  return (
    item.versionKey !== null &&
    item.status !== "仅参考" &&
    item.kind !== "外部资源库"
  );
}

function compareRecentlyEdited(a: CatalogItem, b: CatalogItem) {
  return b.lastEdited.localeCompare(a.lastEdited);
}

function matchesAsset(item: CatalogItem, asset: AssetRef) {
  return item.id === asset.id && item.versionKey === asset.versionKey;
}

type AssetDetails = {
  asset: AssetRef;
  result: { variants: AssetVariant[] } | { error: string };
};

type HoverPreview = {
  intent: PreviewIntent;
  prepareTimer: number;
  playTimer: number;
};

function CardPreview({ preview, title }: { preview: PreviewState; title: string }) {
  if (preview.kind === "ready") {
    return (
      <PreviewFrame
        className="asset-card-preview-frame"
        title={`${title} 卡片预览`}
        url={preview.ticket.url}
        interactive={preview.intent.slot !== "hover"}
      />
    );
  }
  return (
    <div className="stage-message" role="status">
      {preview.kind === "loading" ? "正在加载…" : preview.message}
    </div>
  );
}

export function Gallery() {
  const [category, setCategory] = useState<Category>(categories[0]);
  const { catalog, refresh } = useCatalog();
  const { preview, play, stop: closePreview, stopIfCurrent } = usePreviewPlayback();
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [homeMode, setHomeMode] = useState(true);
  const [assetDetails, setAssetDetails] = useState<AssetDetails | null>(null);
  const [variantChoice, setVariantChoice] = useState<{ asset: AssetRef; id: string } | null>(null);
  const [detailsAttempt, setDetailsAttempt] = useState(0);

  const [customNames, setCustomNames] = useState<Record<string, string>>({});
  const assetsRepository = catalog.snapshot?.assetsRepository ?? null;
  const [renamingCardId, setRenamingCardId] = useState<string | null>(null);
  const [cardDraftName, setCardDraftName] = useState("");
  const [contextMenu, setContextMenu] = useState<ContextMenuState | null>(null);
  const hovered = useRef<HoverPreview | null>(null);

  const [searchQuery, setSearchQuery] = useState("");
  const [activeTag, setActiveTag] = useState<string | null>(null);
  const [techFilter, setTechFilter] = useState("all");
  const [tierFilter, setTierFilter] = useState<TierFilter>("all");
  const [sortMode, setSortMode] = useState<SortMode>("recent");
  const [viewMode, setViewMode] = useState<ViewMode>("grid");

  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [inspectorCollapsed, setInspectorCollapsed] = useState(false);
  const [inspectorWidth, setInspectorWidth] = useState(392);

  const cardMediaRef = useRef<HTMLDivElement>(null);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const cardRenameInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    let active = true;
    void loadCustomNames().then((names) => {
      if (active) setCustomNames(names);
    });
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    if (!renamingCardId) return;
    const input = cardRenameInputRef.current;
    if (!input) return;
    input.focus();
    input.select();
  }, [renamingCardId]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        if (homeMode) setHomeMode(false);
        requestAnimationFrame(() => searchInputRef.current?.focus());
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [homeMode]);

  const getDisplayName = (item: CatalogItem) =>
    customNames[item.id] ?? item.name;

  const handleRenameAsset = (id: string, nextName: string) => {
    const trimmed = nextName.trim();
    setCustomNames((prev) => {
      const next = { ...prev };
      if (!trimmed) delete next[id];
      else next[id] = trimmed;
      return next;
    });
    void saveCustomName(id, trimmed)
      .then(setCustomNames)
      .catch(() => undefined);
  };

  const beginCardRename = (item: CatalogItem) => {
    setCardDraftName(getDisplayName(item));
    setRenamingCardId(item.id);
  };

  const commitCardRename = (item: CatalogItem) => {
    const trimmed = cardDraftName.trim();
    if (trimmed === item.name) {
      handleRenameAsset(item.id, "");
    } else if (trimmed !== getDisplayName(item)) {
      handleRenameAsset(item.id, trimmed);
    }
    setRenamingCardId(null);
  };

  const assetsAuthorized = catalog.snapshot?.authorized === true;
  const items = catalog.snapshot?.items;
  const activeItems = useMemo(
    () =>
      items?.filter(
            (item) =>
              item.status !== "淘汰" &&
              item.status !== "仅参考" &&
              item.kind !== "外部资源库" &&
              item.version !== null,
          ) ?? [],
    [items],
  );

  useEffect(() => {
    if (!assetsAuthorized || window.matchMedia(REDUCED_MOTION_QUERY).matches) return;
    const firstCards = activeItems
      .filter(canPreviewItem)
      .sort(compareRecentlyEdited)
      .slice(0, STARTUP_PREVIEW_COUNT);
    for (const { id, versionKey } of firstCards) {
      if (versionKey) void preparePreview({ id, versionKey });
    }
  }, [activeItems, assetsAuthorized]);

  const categoryCounts = useMemo(() => {
    const map = new Map<string, number>();
    for (const cat of categories) {
      map.set(
        cat.id,
        activeItems.filter((item) => belongsToCategory(item, cat)).length,
      );
    }
    return map;
  }, [activeItems]);

  const collections = useMemo(() => {
    const counts = new Map<string, number>();
    for (const item of activeItems) {
      if (item.kind === "外部资源库") continue;
      for (const tag of item.tags) {
        counts.set(tag, (counts.get(tag) ?? 0) + 1);
      }
    }
    return [...counts.entries()]
      .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0], "zh-CN"))
      .slice(0, 8);
  }, [activeItems]);

  const categoryItems = useMemo(
    () => activeItems.filter((item) => belongsToCategory(item, category)),
    [activeItems, category],
  );

  const availableTech = useMemo(() => {
    const set = new Set<string>();
    for (const item of categoryItems) {
      for (const tech of item.technology) set.add(tech);
    }
    return [...set].sort((a, b) => a.localeCompare(b, "en"));
  }, [categoryItems]);

  const filteredItems = useMemo(() => {
    const keyword = searchQuery.trim().toLowerCase();
    return categoryItems
      .filter((item) => {
        if (activeTag && !item.tags.includes(activeTag)) return false;
        if (techFilter !== "all" && !item.technology.includes(techFilter)) {
          return false;
        }
        if (tierFilter === "official" && !isOfficial(item)) return false;
        if (
          tierFilter === "candidate" &&
          (isOfficial(item) || item.kind === "外部资源库")
        ) {
          return false;
        }
        if (!keyword) return true;
        const displayName = (customNames[item.id] ?? item.name).toLowerCase();
        return (
          displayName.includes(keyword) ||
          item.name.toLowerCase().includes(keyword) ||
          item.kind.toLowerCase().includes(keyword) ||
          item.technology.some((t) => t.toLowerCase().includes(keyword)) ||
          item.tags.some((t) => t.toLowerCase().includes(keyword))
        );
      })
      .sort((a, b) => {
        if (sortMode === "name") {
          const nameA = customNames[a.id] ?? a.name;
          const nameB = customNames[b.id] ?? b.name;
          return nameA.localeCompare(nameB, "zh-CN");
        }
        if (sortMode === "rating") {
          const scoreDiff = (b.rating ?? -1) - (a.rating ?? -1);
          if (scoreDiff !== 0) return scoreDiff;
        }
        return compareRecentlyEdited(a, b);
      });
  }, [
    categoryItems,
    searchQuery,
    activeTag,
    techFilter,
    tierFilter,
    sortMode,
    customNames,
  ]);

  useEffect(() => {
    if (filteredItems.length === 0) {
      setSelectedId(null);
      return;
    }
    if (!selectedId || !filteredItems.some((item) => item.id === selectedId)) {
      setSelectedId(filteredItems[0]!.id);
    }
  }, [filteredItems, selectedId]);

  const selectedIndex = useMemo(
    () => filteredItems.findIndex((item) => item.id === selectedId),
    [filteredItems, selectedId],
  );
  const selectedItem =
    selectedIndex >= 0 ? filteredItems[selectedIndex]! : null;

  const selectedVersionKey = assetsAuthorized ? selectedItem?.versionKey : null;
  const selectedAssetId = selectedItem?.id;
  useEffect(() => {
    if (homeMode || !selectedAssetId || !selectedVersionKey) return;
    const asset = { id: selectedAssetId, versionKey: selectedVersionKey };
    let active = true;
    void readAssetDetails(asset).then(
      (variants) => {
        if (active) setAssetDetails({ asset, result: { variants } });
      },
      (error: unknown) => {
        if (active) setAssetDetails({ asset, result: { error: assetErrorMessage(error) } });
      },
    );
    return () => { active = false; };
  }, [selectedAssetId, selectedVersionKey, detailsAttempt, homeMode]);

  const details = selectedItem && assetsAuthorized && assetDetails &&
    matchesAsset(selectedItem, assetDetails.asset) ? assetDetails.result : null;
  const variants = details && "variants" in details ? details.variants : [];
  const selectedVariant = selectedItem && variantChoice &&
    matchesAsset(selectedItem, variantChoice.asset)
    ? variants.find((variant) => variant.id === variantChoice.id)
    : undefined;

  const visiblePreview = preview && preview.intent.slot !== "hover" &&
    !homeMode && selectedItem && assetsAuthorized &&
    matchesAsset(selectedItem, preview.intent.asset) &&
    (preview.intent.slot === "card" ? viewMode !== "list" : !inspectorCollapsed)
    ? preview : null;
  const cardPreview = visiblePreview?.intent.slot === "card" ? visiblePreview : null;
  const workbenchPreview = visiblePreview?.intent.slot === "workbench" ? visiblePreview : null;
  const hoverPreview = preview?.intent.slot === "hover" && preview.kind === "ready" &&
    !homeMode && assetsAuthorized && viewMode !== "list" ? preview : null;

  const cancelHover = useCallback(() => {
    const current = hovered.current;
    if (!current) return;
    hovered.current = null;
    window.clearTimeout(current.prepareTimer);
    window.clearTimeout(current.playTimer);
    stopIfCurrent(current.intent);
  }, [stopIfCurrent]);

  useLayoutEffect(() => {
    cancelHover();
  }, [assetsAuthorized, cancelHover, category, contextMenu, filteredItems, homeMode, renamingCardId, viewMode]);

  useEffect(() => {
    const preference = window.matchMedia(REDUCED_MOTION_QUERY);
    preference.addEventListener("change", cancelHover);
    window.addEventListener("blur", cancelHover);
    return () => {
      preference.removeEventListener("change", cancelHover);
      window.removeEventListener("blur", cancelHover);
      cancelHover();
    };
  }, [cancelHover]);

  useEffect(() => {
    if (preview && preview.intent.slot !== "hover" && !visiblePreview) stopIfCurrent(preview.intent);
  }, [preview, visiblePreview, stopIfCurrent]);

  useEffect(() => {
    const playing = cardPreview ?? hoverPreview;
    const card = cardMediaRef.current?.closest("article");
    if (!playing || !card) return;
    const observer = new IntersectionObserver(([entry]) => {
      if (!entry || entry.isIntersecting) return;
      if (playing.intent.slot === "hover" && hovered.current?.intent === playing.intent) {
        cancelHover();
      } else {
        stopIfCurrent(playing.intent);
      }
    }, { root: card.closest(".gallery-scroll") });
    observer.observe(card);
    return () => observer.disconnect();
  }, [cancelHover, cardPreview, hoverPreview, stopIfCurrent]);

  const startCardHover = (event: ReactPointerEvent<HTMLLIElement>, item: CatalogItem) => {
    if (
      event.pointerType !== "mouse" || event.buttons !== 0 || !assetsAuthorized ||
      viewMode === "list" || contextMenu || renamingCardId || visiblePreview ||
      !item.versionKey || !canPreviewItem(item) ||
      window.matchMedia(REDUCED_MOTION_QUERY).matches
    ) return;

    cancelHover();
    const asset = { id: item.id, versionKey: item.versionKey };
    const variantId = item.id === selectedId ? selectedVariant?.id ?? null : null;
    const intent: PreviewIntent = { asset, slot: "hover", variantId };
    let preparation: ReturnType<typeof preparePreview> | undefined;
    hovered.current = {
      intent,
      prepareTimer: window.setTimeout(() => {
        preparation = preparePreview(asset);
      }, HOVER_PREPARE_MS),
      playTimer: window.setTimeout(async () => {
        let status = await preparation;
        if (hovered.current?.intent !== intent) return;
        if (status === "busy") status = await preparePreview(asset);
        if (status === "ready" && hovered.current?.intent === intent) play(intent);
      }, HOVER_PLAY_MS),
    };
  };

  const showPreview = (
    item: CatalogItem,
    slot: "card" | "workbench" = "workbench",
    variantId = item.id === selectedItem?.id ? selectedVariant?.id ?? null : null,
  ) => {
    if (!assetsAuthorized || !item.versionKey) return;
    setSelectedId(item.id);
    if (slot === "workbench" && inspectorCollapsed) setInspectorCollapsed(false);
    play({ asset: { id: item.id, versionKey: item.versionKey }, slot, variantId });
    cancelHover();
  };

  const selectVariant = (variant: AssetVariant) => {
    if (!selectedItem?.versionKey) return;
    setVariantChoice({
      asset: { id: selectedItem.id, versionKey: selectedItem.versionKey },
      id: variant.id,
    });
    showPreview(selectedItem, cardPreview ? "card" : "workbench", variant.id);
  };

  const cloudLabel =
    catalog.kind === "ready"
      ? "已连接 Notion"
      : catalog.kind === "loading"
        ? "同步中…"
        : catalog.kind === "failed"
          ? catalog.message
          : "未连接云端";
  const syncDate = catalog.snapshot ? new Date(catalog.snapshot.syncedAt) : null;
  const lastSync = syncDate && Number.isFinite(syncDate.getTime())
    ? syncDate.toLocaleString("zh-CN", { dateStyle: "short", timeStyle: "short" })
    : null;

  const handleSelectCategory = (next: Category) => {
    setCategory(next);
    setActiveTag(null);
    setTechFilter("all");
    setTierFilter("all");
    setHomeMode(false);
  };

  const handleEnterFromHome = (categoryId: string, initialQuery?: string) => {
    const found =
      categories.find((entry) => entry.id === categoryId) ?? categories[0];
    setCategory(found);
    setActiveTag(null);
    setTechFilter("all");
    setTierFilter("all");
    if (typeof initialQuery === "string") setSearchQuery(initialQuery);
    setHomeMode(false);
  };

  const handleSelectCard = (item: CatalogItem) => {
    cancelHover();
    if (selectedId !== item.id && visiblePreview) {
      closePreview();
    }
    setSelectedId(item.id);
    if (inspectorCollapsed) setInspectorCollapsed(false);
  };

  const handleCardContextMenu = (
    event: ReactMouseEvent<HTMLElement>,
    item: CatalogItem,
  ) => {
    event.preventDefault();
    event.stopPropagation();
    handleSelectCard(item);
    setContextMenu({
      x: event.clientX,
      y: event.clientY,
      itemId: item.id,
      canPreview: assetsAuthorized && canPreviewItem(item),
      isPreviewing: Boolean(visiblePreview && matchesAsset(item, visiblePreview.intent.asset)),
    });
  };

  const startResize = (event: ReactPointerEvent<HTMLDivElement>) => {
    event.preventDefault();
    const startX = event.clientX;
    const startWidth = inspectorWidth;

    const onMove = (moveEvent: PointerEvent) => {
      const delta = startX - moveEvent.clientX;
      const clamped = Math.max(340, Math.min(680, startWidth + delta));
      setInspectorWidth(clamped);
    };

    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      document.body.classList.remove("is-resizing");
    };

    document.body.classList.add("is-resizing");
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  const homeCategories = useMemo(
    () =>
      categories.map((entry) => ({
        id: entry.id,
        label: entry.label,
        count: categoryCounts.get(entry.id) ?? 0,
        Icon: entry.Icon,
      })),
    [categoryCounts],
  );

  const hasFilters =
    searchQuery.trim().length > 0 ||
    activeTag !== null ||
    techFilter !== "all" ||
    tierFilter !== "all";

  const tierOptions = [
    { value: "all", label: "全部状态" },
    { value: "official", label: "正式" },
    { value: "candidate", label: "候选" },
  ];

  const techOptions = [
    { value: "all", label: "全部技术栈" },
    ...availableTech.map((tech) => ({ value: tech, label: tech })),
  ];

  const sortOptions = [
    { value: "recent", label: "最近更新" },
    { value: "name", label: "名称" },
    { value: "rating", label: "评分" },
  ];

  const viewModes: { id: ViewMode; label: string; Icon: typeof LayoutGrid }[] =
    [
      { id: "grid", label: "网格", Icon: LayoutGrid },
      { id: "split", label: "宽卡", Icon: Columns2 },
      { id: "list", label: "列表", Icon: List },
    ];

  return (
    <div className="studio-shell">
      <WindowTitlebar
        sidebarCollapsed={sidebarCollapsed}
        inspectorCollapsed={inspectorCollapsed}
        homeMode={homeMode}
        canRefresh={catalog.kind !== "local"}
        refreshing={catalog.kind === "loading"}
        onToggleSidebar={() => {
          if (homeMode) setHomeMode(false);
          setSidebarCollapsed((value) => !value);
        }}
        onToggleInspector={() => {
          if (homeMode) setHomeMode(false);
          setInspectorCollapsed((value) => !value);
        }}
        onToggleHome={() => {
          if (!homeMode) closePreview();
          setHomeMode((value) => !value);
        }}
        onRefresh={refresh}
      />

      <AnimatePresence mode="wait">
        {homeMode ? (
          <StudioHome
            key="studio-home"
            categories={homeCategories}
            onEnterCategory={handleEnterFromHome}
          />
        ) : (
          <motion.div
            key="studio-workspace"
            className="studio-workspace"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.18, ease: [0.22, 1, 0.36, 1] }}
            style={{
              gridTemplateColumns: [
                sidebarCollapsed ? "0px" : "224px",
                "minmax(0, 1fr)",
                inspectorCollapsed ? "0px" : `1px ${inspectorWidth}px`,
              ].join(" "),
            }}
          >
            <aside
              className={cn("studio-sidebar", sidebarCollapsed && "is-collapsed")}
              aria-hidden={sidebarCollapsed || undefined}
            >
              <button
                type="button"
                className="studio-brand"
                onClick={() => setHomeMode(true)}
                aria-label="欢迎页"
              >
                <span className="studio-brand-title">
                  Personal
                  <br />
                  Design Studio
                </span>
              </button>

              <nav className="studio-nav" aria-label="素材分类">
                {categories.map((entry) => {
                  const active = entry.id === category.id && activeTag === null;
                  const count = categoryCounts.get(entry.id) ?? 0;
                  return (
                    <motion.button
                      key={entry.id}
                      type="button"
                      className={cn("studio-nav-item", active && "is-active")}
                      data-category={entry.id}
                      aria-label={entry.label}
                      aria-current={active ? "page" : undefined}
                      whileTap={{ scale: 0.98 }}
                      transition={SPRING_BOUNCY}
                      onClick={() => handleSelectCategory(entry)}
                    >
                      {active && (
                        <motion.span
                          layoutId="nav-active-pill"
                          className="studio-nav-pill"
                          transition={SPRING_BOUNCY}
                        />
                      )}
                      <span className="studio-nav-icon">
                        <entry.Icon
                          size={15}
                          strokeWidth={1.7}
                          aria-hidden="true"
                        />
                      </span>
                      <span className="studio-nav-label">{entry.label}</span>
                      {catalog.kind === "ready" && (
                        <span className="studio-nav-count" aria-hidden="true">
                          {count}
                        </span>
                      )}
                    </motion.button>
                  );
                })}
              </nav>

              {collections.length > 0 && (
                <section className="studio-collections" aria-label="标签">
                  <div className="studio-collections-list">
                    {collections.map(([tag, count]) => (
                      <motion.button
                        key={tag}
                        type="button"
                        className={cn(
                          "studio-collection-item",
                          activeTag === tag && "is-active",
                        )}
                        whileTap={{ scale: 0.98 }}
                        transition={SPRING_BOUNCY}
                        onClick={() =>
                          setActiveTag((current) =>
                            current === tag ? null : tag,
                          )
                        }
                      >
                        <Folder
                          size={14}
                          strokeWidth={1.65}
                          aria-hidden="true"
                        />
                        <span className="studio-collection-name">{tag}</span>
                        <span className="studio-nav-count" aria-hidden="true">
                          {count}
                        </span>
                      </motion.button>
                    ))}
                  </div>
                </section>
              )}

              {catalog.kind !== "ready" && (
                <div className="studio-sidebar-footer">
                  <div
                    className="studio-cloud-status"
                    role="status"
                    data-state={catalog.kind}
                  >
                    {catalog.kind === "loading" ? (
                      <Cloud size={14} strokeWidth={1.7} aria-hidden="true" />
                    ) : (
                      <CloudOff size={14} strokeWidth={1.7} aria-hidden="true" />
                    )}
                    <span>{cloudLabel}</span>
                  </div>
                  {lastSync && <p className="studio-last-sync">上次同步 {lastSync}</p>}
                  {catalog.kind === "failed" && catalog.snapshot && (
                    <button type="button" className="studio-btn-ghost" onClick={refresh}>
                      重试连接
                    </button>
                  )}
                </div>
              )}
            </aside>

            <main className="studio-gallery">
              <div className="gallery-topbar">
                <label className="gallery-search">
                  <Search size={14} strokeWidth={1.7} aria-hidden="true" />
                  <input
                    ref={searchInputRef}
                    type="search"
                    value={searchQuery}
                    onChange={(event) => setSearchQuery(event.target.value)}
                    placeholder="搜索"
                    aria-label="搜索素材"
                  />
                  {searchQuery && (
                    <button
                      type="button"
                      className="gallery-search-clear"
                      onClick={() => setSearchQuery("")}
                      aria-label="清空"
                    >
                      <X size={13} strokeWidth={1.8} aria-hidden="true" />
                    </button>
                  )}
                </label>

                <div
                  className="gallery-view-switch"
                  role="group"
                  aria-label="视图"
                >
                  {viewModes.map(({ id, label, Icon }) => {
                    const active = viewMode === id;
                    return (
                      <motion.button
                        key={id}
                        type="button"
                        className={cn("view-switch-btn", active && "is-active")}
                        whileTap={{ scale: 0.9 }}
                        transition={SPRING_BOUNCY}
                        onClick={() => setViewMode(id)}
                        aria-label={label}
                        title={label}
                      >
                        {active && (
                          <motion.span
                            layoutId="view-mode-thumb"
                            className="view-switch-thumb"
                            transition={SPRING_BOUNCY}
                          />
                        )}
                        <Icon size={15} strokeWidth={1.7} aria-hidden="true" />
                      </motion.button>
                    );
                  })}
                </div>
              </div>

              <div className="gallery-heading-row">
                <div className="gallery-heading-main">
                  <h1>{category.label}</h1>
                </div>
              </div>

              <div className="gallery-filters">
                <div className="gallery-filter-pills">
                  {category.id !== "external" && (
                    <StudioSelect
                      value={tierFilter}
                      options={tierOptions}
                      ariaLabel="状态筛选"
                      onChange={(next) => setTierFilter(next as TierFilter)}
                    />
                  )}

                  {availableTech.length > 0 && (
                    <StudioSelect
                      value={techFilter}
                      options={techOptions}
                      ariaLabel="技术栈筛选"
                      onChange={setTechFilter}
                    />
                  )}

                  {activeTag && (
                    <motion.button
                      type="button"
                      className="filter-active-chip"
                      whileTap={{ scale: 0.95 }}
                      transition={SPRING_BOUNCY}
                      onClick={() => setActiveTag(null)}
                    >
                      <span>{activeTag}</span>
                      <X size={12} strokeWidth={1.8} aria-hidden="true" />
                    </motion.button>
                  )}

                  {hasFilters && (
                    <button
                      type="button"
                      className="filter-reset-btn"
                      onClick={() => {
                        setSearchQuery("");
                        setActiveTag(null);
                        setTechFilter("all");
                        setTierFilter("all");
                      }}
                    >
                      重置
                    </button>
                  )}
                </div>

                <StudioSelect
                  value={sortMode}
                  options={sortOptions}
                  ariaLabel="排序"
                  variant="plain"
                  align="right"
                  onChange={(next) => setSortMode(next as SortMode)}
                />
              </div>

              <div className="gallery-scroll">
                {filteredItems.length === 0 ? (
                  <section
                    className="gallery-empty-stage"
                    aria-labelledby="empty-title"
                  >
                    <GlyphBackground
                      className="gallery-empty-canvas"
                      glowColor="#4a4741"
                      shapeColor="#b85648"
                      fontSize={11}
                      rest={0.028}
                      haze={0.2}
                      hoverInk={0.44}
                    >
                      <div className="gallery-empty-content">
                        <h2 id="empty-title">
                          {catalog.kind === "failed" && !catalog.snapshot
                            ? cloudLabel
                            : catalog.kind === "loading" && !catalog.snapshot
                            ? "加载中…"
                            : "暂无素材"}
                        </h2>
                        {catalog.kind === "failed" && !catalog.snapshot ? (
                          <button type="button" className="studio-btn-outline" onClick={refresh}>
                            重试连接
                          </button>
                        ) : hasFilters && (
                          <button
                            type="button"
                            className="studio-btn-outline"
                            onClick={() => {
                              setSearchQuery("");
                              setActiveTag(null);
                              setTechFilter("all");
                              setTierFilter("all");
                            }}
                          >
                            清除筛选
                          </button>
                        )}
                      </div>
                    </GlyphBackground>
                  </section>
                ) : (
                  <motion.ul
                    key={`${category.id}-${viewMode}`}
                    className={cn("asset-grid", `is-${viewMode}`)}
                    initial={{ opacity: 0, y: 6 }}
                    animate={{ opacity: 1, y: 0 }}
                    transition={{ duration: 0.2, ease: [0.22, 1, 0.36, 1] }}
                  >
                    {filteredItems.map((item, idx) => {
                      const selected = item.id === selectedId;
                      const displayName = getDisplayName(item);
                      const isRenaming = renamingCardId === item.id;
                      const playing = selected && cardPreview
                        ? cardPreview
                        : hoverPreview && matchesAsset(item, hoverPreview.intent.asset) ? hoverPreview : null;
                      const manualPlaying = playing?.intent.slot === "card" ? playing : null;
                      const isHoverPlaying = playing?.intent.slot === "hover";
                      const subtitle = (
                        category.id === "all" || category.id === "favorites"
                          ? [item.kind, ...item.technology.slice(0, 2)]
                          : item.technology.slice(0, 3)
                      ).join(" · ");
                      return (
                        <li
                          key={item.id}
                          onPointerEnter={(event) => startCardHover(event, item)}
                          onPointerLeave={() => {
                            if (hovered.current && matchesAsset(item, hovered.current.intent.asset)) cancelHover();
                          }}
                        >
                          <motion.article
                            className={cn(
                              "asset-card",
                              selected && "is-selected",
                              viewMode === "list" && "is-list",
                            )}
                            whileHover={{ y: viewMode === "list" || manualPlaying ? 0 : -2 }}
                            whileTap={playing ? undefined : { scale: 0.985 }}
                            transition={SPRING_BOUNCY}
                            onClick={() => {
                              if (isHoverPlaying) {
                                showPreview(item, "card");
                                setInspectorCollapsed(false);
                              } else {
                                handleSelectCard(item);
                              }
                            }}
                            onContextMenu={(event) =>
                              handleCardContextMenu(event, item)
                            }
                          >
                            {viewMode !== "list" && (
                              <div className="asset-card-media" ref={playing ? cardMediaRef : undefined}>
                                {(!playing || isHoverPlaying) && (
                                  <AssetCover
                                    item={item}
                                    displayName={displayName}
                                    index={idx}
                                    canLoad={assetsAuthorized}
                                  />
                                )}
                                {playing && <CardPreview preview={playing} title={displayName} />}
                              </div>
                            )}

                            <div className="asset-card-meta">
                              <div className="asset-card-text">
                                {isRenaming ? (
                                  <div
                                    className="card-rename-row"
                                    onClick={(event) => event.stopPropagation()}
                                  >
                                    <input
                                      ref={cardRenameInputRef}
                                      type="text"
                                      value={cardDraftName}
                                      maxLength={120}
                                      aria-label="重命名素材"
                                      onChange={(event) =>
                                        setCardDraftName(event.target.value)
                                      }
                                      onBlur={() => commitCardRename(item)}
                                      onKeyDown={(event) => {
                                        if (event.key === "Enter") {
                                          event.preventDefault();
                                          commitCardRename(item);
                                        } else if (event.key === "Escape") {
                                          event.preventDefault();
                                          setRenamingCardId(null);
                                        }
                                      }}
                                    />
                                    <button
                                      type="button"
                                      className="card-rename-confirm"
                                      aria-label="保存"
                                      onMouseDown={(event) =>
                                        event.preventDefault()
                                      }
                                      onClick={() => commitCardRename(item)}
                                    >
                                      <Check
                                        size={12}
                                        strokeWidth={2}
                                        aria-hidden="true"
                                      />
                                    </button>
                                  </div>
                                ) : (
                                  <h3
                                    onDoubleClick={(event) => {
                                      event.stopPropagation();
                                      beginCardRename(item);
                                    }}
                                    title={displayName}
                                  >
                                    {displayName}
                                  </h3>
                                )}
                                <p>{subtitle}</p>
                              </div>

                              {!isRenaming && (
                                <div className="asset-card-right">
                                  {viewMode !== "list" && assetsAuthorized && canPreviewItem(item) && (
                                    <button
                                      type="button"
                                      className="asset-card-try"
                                      onClick={(event) => {
                                        event.stopPropagation();
                                        if (manualPlaying && manualPlaying.kind !== "failed") closePreview();
                                        else showPreview(item, "card");
                                      }}
                                    >
                                      {manualPlaying && manualPlaying.kind !== "failed" ? (
                                        <><Square size={11} aria-hidden="true" />停止</>
                                      ) : (
                                        <><Play size={11} aria-hidden="true" />{manualPlaying ? "重试预览" : "试用"}</>
                                      )}
                                    </button>
                                  )}
                                  <motion.button
                                    type="button"
                                    className="asset-card-icon-btn"
                                    whileHover={{ scale: 1.12 }}
                                    whileTap={{ scale: 0.9 }}
                                    transition={SPRING_BOUNCY}
                                    aria-label="重命名"
                                    title="重命名"
                                    onClick={(event) => {
                                      event.stopPropagation();
                                      beginCardRename(item);
                                    }}
                                  >
                                    <Pencil
                                      size={12}
                                      strokeWidth={1.7}
                                      aria-hidden="true"
                                    />
                                  </motion.button>
                                  {item.favorite && (
                                    <Star
                                      size={13}
                                      strokeWidth={1.7}
                                      className="asset-fav-star"
                                      aria-label="已收藏"
                                    />
                                  )}
                                </div>
                              )}
                            </div>
                          </motion.article>
                        </li>
                      );
                    })}
                  </motion.ul>
                )}
              </div>
            </main>

            {!inspectorCollapsed && (
              <div
                className="studio-resizer"
                role="separator"
                aria-orientation="vertical"
                aria-label="调整预览宽度"
                onPointerDown={startResize}
              />
            )}

            {!inspectorCollapsed && (
              <PreviewWorkbench
                item={selectedItem}
                displayName={
                  selectedItem ? getDisplayName(selectedItem) : ""
                }
                hasCustomName={Boolean(
                  selectedItem && customNames[selectedItem.id],
                )}
                assetsRepository={assetsRepository}
                itemIndex={selectedIndex >= 0 ? selectedIndex : 0}
                canPreview={
                  assetsAuthorized && selectedItem !== null && canPreviewItem(selectedItem)
                }
                preview={workbenchPreview}
                variants={variants}
                selectedVariant={selectedVariant}
                detailsError={details && "error" in details ? details.error : undefined}
                onSelectVariant={selectVariant}
                onRetryDetails={() => {
                  setAssetDetails(null);
                  setDetailsAttempt((value) => value + 1);
                }}
                onOpenPreview={showPreview}
                onClosePreview={closePreview}
                onRename={handleRenameAsset}
              />
            )}
          </motion.div>
        )}
      </AnimatePresence>

      <StudioContextMenu
        menu={contextMenu}
        onClose={() => setContextMenu(null)}
        onPreview={(id) => {
          const target = filteredItems.find((entry) => entry.id === id);
          if (target) showPreview(target);
        }}
        onStopPreview={closePreview}
        onRename={(id) => {
          const target = filteredItems.find((entry) => entry.id === id);
          if (target) beginCardRename(target);
        }}
        onCopy={(id) => {
          const target = filteredItems.find((entry) => entry.id === id);
          if (target) {
            void copyText(
              buildAgentInstruction(
                target,
                getDisplayName(target),
                assetsRepository,
                target.id === selectedItem?.id ? selectedVariant : undefined,
              ),
            ).catch(() => undefined);
          }
        }}
      />
    </div>
  );
}
