import { type KeyboardEvent, type ReactNode, useId, useRef } from "react";
import styles from "./SettingsTabs.module.css";
import { type SettingsTab, TABS } from "./tabs";

export interface SettingsTabsProps {
  selected: SettingsTab;
  onSelect: (tab: SettingsTab) => void;
  /** What each tab shows. */
  panels: Record<SettingsTab, ReactNode>;
}

/**
 * The tab bar over Settings and the panel of the chosen tab. Every panel stays
 * mounted, hidden when it is not chosen, so a half-filled field or an open
 * question is still there on coming back to its tab. The arrow keys, Home and
 * End move between the tabs and open the one they land on. The bar stays
 * pinned at the top while the panel under it scrolls.
 */
export function SettingsTabs({
  selected,
  onSelect,
  panels,
}: SettingsTabsProps) {
  const id = useId();
  const list = useRef<HTMLDivElement>(null);
  const tabId = (tab: SettingsTab) => `${id}-tab-${tab}`;
  const panelId = (tab: SettingsTab) => `${id}-panel-${tab}`;

  function select(tab: SettingsTab) {
    if (tab === selected) return;
    onSelect(tab);
    // A tab opens at its top, not as far down as the last one was scrolled.
    // The bar stays pinned, so it is the screen's scrolling area that goes
    // back to the top.
    list.current?.closest("main")?.scrollTo?.({ top: 0 });
  }

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    const at = TABS.findIndex((tab) => tab.id === selected);
    const to =
      event.key === "ArrowRight"
        ? (at + 1) % TABS.length
        : event.key === "ArrowLeft"
          ? (at - 1 + TABS.length) % TABS.length
          : event.key === "Home"
            ? 0
            : event.key === "End"
              ? TABS.length - 1
              : null;
    if (to === null) return;
    event.preventDefault();
    const tab = TABS[to].id;
    select(tab);
    document.getElementById(tabId(tab))?.focus();
  }

  return (
    <>
      <div
        ref={list}
        role="tablist"
        aria-label="Settings"
        className={styles.tabList}
        onKeyDown={onKeyDown}
      >
        {TABS.map((tab) => {
          const isSelected = tab.id === selected;
          return (
            <button
              key={tab.id}
              type="button"
              role="tab"
              id={tabId(tab.id)}
              aria-selected={isSelected}
              aria-controls={panelId(tab.id)}
              tabIndex={isSelected ? 0 : -1}
              className={styles.tab}
              onClick={() => select(tab.id)}
            >
              {tab.label}
            </button>
          );
        })}
      </div>
      {TABS.map((tab) => (
        <div
          key={tab.id}
          role="tabpanel"
          id={panelId(tab.id)}
          aria-labelledby={tabId(tab.id)}
          hidden={tab.id !== selected}
        >
          {panels[tab.id]}
        </div>
      ))}
    </>
  );
}
