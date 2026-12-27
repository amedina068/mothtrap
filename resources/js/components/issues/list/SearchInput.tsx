import { Search, X } from 'lucide-react';
import type { Ref } from 'react';
import { useCallback, useEffect, useId, useRef, useState } from 'react';

import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import type { SearchParts } from '@/lib/issue-filters';
import { hasSearchFilter, parseSearch } from '@/lib/issue-filters';
import { looksLikeShortId } from '@/lib/short-id';

/** A shortcut to a filter for a text that looks like a user or a URL. */
function suggestion(
    query: string,
): { label: string; parts: SearchParts } | null {
    const empty = { user: null, url: null, tags: [], query: null };

    if (/^[^\s@]+@[^\s@]+$/.test(query)) {
        return {
            label: `Show the errors of the user ${query}`,
            parts: { ...empty, user: query },
        };
    }

    if (/^(https?:\/\/|\/)\S+$/.test(query)) {
        return {
            label: `Show the errors on the URL ${query}`,
            parts: { ...empty, url: query },
        };
    }

    return null;
}

/** The wait after the last key before the search goes to the server. */
const SEARCH_DELAY_MS = 300;

function normalize(text: string): string | null {
    const query = text.trim();

    return query === '' ? null : query;
}

type SearchInputProps = {
    /** The search of the URL. Null when the URL has none. */
    value: string | null;
    /** Sends a new search. Null removes the search. */
    onSearch: (query: string | null) => void;
    /**
     * Opens the issue of a short id, for example `MOTH-48213`. Enter calls
     * it for a short id. A pause in the typing only searches.
     */
    onOpen?: (shortId: string) => void;
    /** Takes the filters of the text, for example `user:42`. */
    onFilter: (parts: SearchParts) => void;
    ref?: Ref<HTMLInputElement>;
};

/**
 * The search of the issue list. The text is local state, so a reload of
 * the list never removes a key that the user typed after a send. The text
 * takes the URL value only when that value is not the last value that this
 * input sent, for example after "Clear the filters" or the Back button.
 */
export function SearchInput({
    value,
    onSearch,
    onOpen,
    onFilter,
    ref,
}: SearchInputProps) {
    const id = useId();
    const input = useRef<HTMLInputElement | null>(null);
    const [text, setText] = useState(value ?? '');
    const [sent, setSent] = useState(value);
    const [urlValue, setUrlValue] = useState(value);

    if (value !== urlValue) {
        setUrlValue(value);

        if (value !== sent) {
            setText(value ?? '');
            setSent(value);
        }
    }

    // The parent makes a new callback on each render. The timer calls the
    // newest one, so it sends with the newest filters.
    const latestOnSearch = useRef(onSearch);
    useEffect(() => {
        latestOnSearch.current = onSearch;
    });

    const send = useCallback((raw: string) => {
        const query = normalize(raw);
        setSent(query);
        latestOnSearch.current(query);
    }, []);

    useEffect(() => {
        // A filter waits for Enter: its value is not complete while the
        // person types.
        if (normalize(text) === sent || hasSearchFilter(parseSearch(text))) {
            return;
        }

        const timer = setTimeout(() => send(text), SEARCH_DELAY_MS);

        return () => clearTimeout(timer);
    }, [text, sent, send]);

    function setRefs(element: HTMLInputElement | null): void {
        input.current = element;

        if (typeof ref === 'function') {
            ref(element);
        } else if (ref) {
            ref.current = element;
        }
    }

    function apply(parts: SearchParts): void {
        setText(parts.query ?? '');
        setSent(parts.query);
        onFilter(parts);
        input.current?.focus();
    }

    const query = normalize(text);
    const typed = parseSearch(text);
    const offer = query === null ? null : suggestion(query);

    return (
        <div className="flex min-w-0 flex-1 flex-col items-start gap-1">
            <div className="relative w-full min-w-0">
                <label htmlFor={id} className="sr-only">
                    Search the title and the culprit
                </label>
                <Search
                    aria-hidden="true"
                    className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground"
                />
                <Input
                    ref={setRefs}
                    id={id}
                    type="search"
                    value={text}
                    placeholder="Search errors, user:, url: or key:value"
                    autoComplete="off"
                    enterKeyHint="search"
                    className="pr-11 pl-9 [&::-webkit-search-cancel-button]:hidden"
                    onChange={(event) => setText(event.target.value)}
                    onKeyDown={(event) => {
                        if (event.key !== 'Enter') {
                            return;
                        }

                        event.preventDefault();

                        if (hasSearchFilter(typed)) {
                            apply(typed);
                        } else if (
                            onOpen &&
                            query !== null &&
                            looksLikeShortId(query)
                        ) {
                            setSent(query);
                            onOpen(query);
                        } else {
                            send(text);
                        }
                    }}
                />
                {text !== '' && (
                    <button
                        type="button"
                        aria-label="Clear the search"
                        className="absolute top-1/2 right-1 flex size-8 -translate-y-1/2 items-center justify-center rounded-md text-muted-foreground focus-ring transition-colors outline-none hover:text-foreground pointer-coarse:right-0 pointer-coarse:size-10"
                        onClick={() => {
                            setText('');
                            send('');
                            input.current?.focus();
                        }}
                    >
                        <X aria-hidden="true" className="size-4" />
                    </button>
                )}
            </div>
            {hasSearchFilter(typed) && (
                <p className="text-sm text-muted-foreground">
                    Press Enter to filter.
                </p>
            )}
            {offer && (
                <Button
                    variant="link"
                    size="sm"
                    className="h-auto max-w-full px-0 text-left wrap-anywhere whitespace-normal pointer-coarse:min-h-10"
                    onClick={() => apply(offer.parts)}
                >
                    {offer.label}
                </Button>
            )}
        </div>
    );
}
