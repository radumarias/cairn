import { type Category } from "../../../lib/workspace";
import { emptyFilter, parseQuery, toggled, writeQuery, type FilterValues } from "./filter";

/** The one filter of the page. Categories are not here: they are `workspace.hidden`. */
class FilterState {
  values = $state<FilterValues>(emptyFilter());

  toggle<K extends keyof FilterValues>(field: K, value: FilterValues[K][number]): void {
    this.values[field] = toggled(this.values[field] as unknown[], value) as FilterValues[K];
  }

  clear(): void {
    this.values = emptyFilter();
  }

  /** Read the filter from the page's query string; returns the hidden categories it names. */
  readUrl(search = location.search): Category[] {
    const { filter, hidden } = parseQuery(search);
    this.values = filter;
    return hidden;
  }

  /** Write the filter into the page's query string, keeping the fragment. */
  writeUrl(hidden: readonly Category[]): void {
    const search = writeQuery(location.search, this.values, hidden);
    if (search === location.search) return;
    history.replaceState(history.state, "", `${location.pathname}${search}${location.hash}`);
  }
}

export const filters = new FilterState();
