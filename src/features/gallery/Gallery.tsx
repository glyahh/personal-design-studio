import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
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
  Star,
  X,
} from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import {
  useEffect,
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
  PreviewWorkbench,
} from "@/components/studio/PreviewWorkbench";
import {
  StudioContextMenu,
  type ContextMenuState,
} from "@/components/studio/StudioContextMenu";
import { StudioHome, type HomeEntry } from "@/components/studio/StudioHome";
import { StudioSelect } from "@/components/studio/StudioSelect";
import { WindowTitlebar } from "@/components/studio/WindowTitlebar";
import { GlyphBackground } from "@/components/ui/backgrounds-glyph";
import { cn } from "@/lib/utils";
import { initialCatalogState, loadCatalog, type CatalogItem } from "./catalog";
import {
  loadCustomNames,
  loadPreview,
  loadStudioConfig,
  releasePreview,
  saveCustomName,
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
    item.version !== null &&
    item.status !== "仅参考" &&
    item.kind !== "外部资源库"
  );
}

export function Gallery() {
  const [category, setCategory] = useState<Category>(categories[0]);
  const [catalog, updateCatalog] = useState(initialCatalogState);
  const [preview, updatePreview] = useState<PreviewState | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [screen, setScreen] = useState<HomeEntry | "workspace">(() =>
    isTauri() ? "preparing" : "launch",
  );
  const homeMode = screen !== "workspace";

  const [customNames, setCustomNames] = useState<Record<string, string>>({});
  const [assetsRepository, setAssetsRepository] = useState<string | null>(null);
  const [renamingCardId, setRenamingCardId] = useState<string | null>(null);
  const [cardDraftName, setCardDraftName] = useState("");
  const [contextMenu, setContextMenu] = useState<ContextMenuState | null>(null);

  const [searchQuery, setSearchQuery] = useState("");
  const [activeTag, setActiveTag] = useState<string | null>(null);
  const [techFilter, setTechFilter] = useState("all");
  const [tierFilter, setTierFilter] = useState<TierFilter>("all");
  const [sortMode, setSortMode] = useState<SortMode>("recent");
  const [viewMode, setViewMode] = useState<ViewMode>("grid");

  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [inspectorCollapsed, setInspectorCollapsed] = useState(false);
  const [inspectorWidth, setInspectorWidth] = useState(392);

  const previewRequest = useRef(0);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const cardRenameInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (screen !== "preparing") return;
    let frame = requestAnimationFrame(() => {
      frame = requestAnimationFrame(() => {
        const startEntrance = () =>
          setScreen((value) => (value === "preparing" ? "launch" : value));
        void getCurrentWindow().show().then(startEntrance, startEntrance);
      });
    });
    return () => cancelAnimationFrame(frame);
  }, [screen]);

  useEffect(() => {
    let active = true;
    void loadCustomNames().then((names) => {
      if (active) setCustomNames(names);
    });
    void loadStudioConfig().then((cfg) => {
      if (active) setAssetsRepository(cfg.assetsRepository);
    });
    if (initialCatalogState().kind !== "local") {
      void loadCatalog().then((result) => {
        if (active) updateCatalog(result);
      });
    }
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
        setScreen("workspace");
        requestAnimationFrame(() => searchInputRef.current?.focus());
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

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

  const refresh = () => {
    updateCatalog({ kind: "loading" });
    void loadCatalog().then(updateCatalog);
  };

  const showPreview = (item: CatalogItem) => {
    setSelectedId(item.id);
    if (inspectorCollapsed) setInspectorCollapsed(false);
    const request = ++previewRequest.current;
    if (preview?.kind === "ready") void releasePreview(preview.ticket.session);
    updatePreview({ kind: "loading", title: item.name });
    void loadPreview(item.id, item.name).then((result) => {
      if (request === previewRequest.current) updatePreview(result);
      else if (result.kind === "ready") {
        void releasePreview(result.ticket.session);
      }
    });
  };

  const closePreview = () => {
    previewRequest.current++;
    if (preview?.kind === "ready") void releasePreview(preview.ticket.session);
    updatePreview(null);
  };

  const activeItems = useMemo(
    () =>
      catalog.kind === "ready"
        ? catalog.items.filter(
            (item) =>
              item.status !== "淘汰" &&
              item.status !== "仅参考" &&
              item.kind !== "外部资源库" &&
              item.version !== null,
          )
        : [],
    [catalog],
  );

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
        return b.lastEdited.localeCompare(a.lastEdited);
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

  const cloudLabel =
    catalog.kind === "ready"
      ? "已连接 Notion"
      : catalog.kind === "loading"
        ? "同步中…"
        : catalog.kind === "failed"
          ? catalog.message
          : "未连接云端";

  const handleSelectCategory = (next: Category) => {
    setCategory(next);
    setActiveTag(null);
    setTechFilter("all");
    setTierFilter("all");
    setScreen("workspace");
  };

  const handleEnterFromHome = (categoryId: string, initialQuery?: string) => {
    const found =
      categories.find((entry) => entry.id === categoryId) ?? categories[0];
    setCategory(found);
    setActiveTag(null);
    setTechFilter("all");
    setTierFilter("all");
    if (typeof initialQuery === "string") setSearchQuery(initialQuery);
    setScreen("workspace");
  };

  const handleSelectCard = (item: CatalogItem) => {
    if (selectedId !== item.id && preview?.kind === "ready") {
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
      canPreview: canPreviewItem(item),
      isPreviewing: Boolean(preview && preview.title === item.name),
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
          setScreen("workspace");
          setSidebarCollapsed((value) => !value);
        }}
        onToggleInspector={() => {
          setScreen("workspace");
          setInspectorCollapsed((value) => !value);
        }}
        onToggleHome={() => setScreen((value) => (value === "workspace" ? "home" : "workspace"))}
        onRefresh={refresh}
      />

      <AnimatePresence mode="wait">
        {homeMode ? (
          <StudioHome
            key="studio-home"
            entry={screen}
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
                onClick={() => setScreen("home")}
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
                          {catalog.kind === "loading"
                            ? "加载中…"
                            : "暂无素材"}
                        </h2>
                        {hasFilters && (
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
                      const subtitle = (
                        category.id === "all" || category.id === "favorites"
                          ? [item.kind, ...item.technology.slice(0, 2)]
                          : item.technology.slice(0, 3)
                      ).join(" · ");
                      return (
                        <li key={item.id}>
                          <motion.article
                            className={cn(
                              "asset-card",
                              selected && "is-selected",
                              viewMode === "list" && "is-list",
                            )}
                            whileHover={{ y: viewMode === "list" ? 0 : -2 }}
                            whileTap={{ scale: 0.985 }}
                            transition={SPRING_BOUNCY}
                            onClick={() => handleSelectCard(item)}
                            onContextMenu={(event) =>
                              handleCardContextMenu(event, item)
                            }
                          >
                            {viewMode !== "list" && (
                              <div className="asset-card-media">
                                <AssetCover
                                  item={item}
                                  displayName={displayName}
                                  index={idx}
                                />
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
                  selectedItem !== null && canPreviewItem(selectedItem)
                }
                preview={preview}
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
              ),
            );
          }
        }}
      />
    </div>
  );
}
