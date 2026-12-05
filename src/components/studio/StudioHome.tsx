import { ArrowRight, Search, type LucideIcon } from "lucide-react";
import { motion } from "motion/react";
import { useState, type FormEvent } from "react";
import { GlyphBackground } from "@/components/ui/backgrounds-glyph";

export interface HomeCategoryEntry {
  id: string;
  label: string;
  count: number;
  Icon: LucideIcon;
}

export type HomeEntry = "preparing" | "launch" | "home";

interface StudioHomeProps {
  entry: HomeEntry;
  categories: HomeCategoryEntry[];
  onEnterCategory: (categoryId: string, initialQuery?: string) => void;
}

const SPRING_SNAPPY = {
  type: "spring" as const,
  stiffness: 480,
  damping: 26,
  mass: 0.72,
};

export function StudioHome({ entry, categories, onEnterCategory }: StudioHomeProps) {
  const [query, setQuery] = useState("");
  const launching = entry !== "home";

  const handleSubmit = (event: FormEvent) => {
    event.preventDefault();
    onEnterCategory("all", query.trim());
  };

  return (
    <motion.section
      className="studio-home"
      data-entry={entry}
      aria-label="欢迎页"
      initial={launching ? false : { opacity: 0 }}
      animate={{ opacity: 1 }}
      exit={{ opacity: 0 }}
      transition={{ duration: 0.2, ease: [0.22, 1, 0.36, 1] }}
    >
      <GlyphBackground
        className="studio-home-canvas"
        glowColor="#4a4741"
        shapeColor="#b85648"
        fontSize={11}
        rest={0.03}
        haze={0.22}
        hoverInk={0.46}
      >
        <div className="studio-home-grid">
          <div className="studio-home-hero">
            <h1 className="studio-home-title">
              Personal
              <br />
              Design Studio
            </h1>

            <form className="studio-home-search" onSubmit={handleSubmit}>
              <Search size={15} strokeWidth={1.7} aria-hidden="true" />
              <input
                type="search"
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                placeholder="搜索"
                aria-label="搜索素材"
              />
              <motion.button
                type="submit"
                className="studio-btn-primary"
                data-enter-gallery="true"
                whileHover={{ scale: 1.02 }}
                whileTap={{ scale: 0.96 }}
                transition={SPRING_SNAPPY}
              >
                <span>进入</span>
                <ArrowRight size={14} strokeWidth={1.8} aria-hidden="true" />
              </motion.button>
            </form>
          </div>

          <div
            className="studio-home-index"
            role="navigation"
            aria-label="分类入口"
          >
            {categories.map((entry, index) => (
              <motion.button
                key={entry.id}
                type="button"
                className="studio-home-tile"
                data-home-category={entry.id}
                onClick={() => onEnterCategory(entry.id)}
                initial={launching ? false : { opacity: 0, y: 8 }}
                animate={{ opacity: 1, y: 0 }}
                whileHover={{ y: -2 }}
                whileTap={{ scale: 0.975 }}
                transition={{
                  ...SPRING_SNAPPY,
                  opacity: {
                    duration: 0.2,
                    delay: Math.min(index * 0.02, 0.14),
                  },
                }}
              >
                <span className="studio-home-tile-main">
                  <entry.Icon size={15} strokeWidth={1.7} aria-hidden="true" />
                  <span>{entry.label}</span>
                </span>
                <span className="studio-home-tile-count">{entry.count}</span>
              </motion.button>
            ))}
          </div>
        </div>
      </GlyphBackground>
    </motion.section>
  );
}
