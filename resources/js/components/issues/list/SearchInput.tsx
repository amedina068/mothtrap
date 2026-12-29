import { Search, X } from 'lucide-react';
import type { FocusEvent, KeyboardEvent, Ref } from 'react';
import { useCallback, useEffect, useId, useRef, useState } from 'react';

import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import type { SearchParts, SearchRejection } from '@/lib/issue-filters';
import { hasSearchFilter, parseSearch } from '@/lib/issue-filters';
import { looksLikeShortId } from '@/lib/short-id';

/** The wait after the last key before the search goes to the server. */
const SEARCH_DELAY_MS = 300;

/** The examples of the menu of an empty field. */
const EXAMPLES = [
    { text: 'ana@example.com', label: 'The errors of one user' },
    { text: '/checkout', label: 'The errors on one URL' },
    { text: 'tenant:acme', label: 'The errors with one tag' },
];

/** The filter that a text with no `key:` added, to take it back. */
export type SearchGuess = NonNullable<SearchParts['guess']> & {
    /** The value of the filter. */
    value: string;
};

/** What the button under the field does, for the text. */
function offer(
    parts: SearchParts,
): { label: string; parts: SearchParts } | null {
    if (parts.guess !== null) {
        const what =
            parts.guess.filter === 'user' ? 'of the user' : 'on the URL';

        return {
            label: `Show the errors ${what} ${parts.guess.text}`,
            parts,
        };
    }

    // A number can be the id of a user. Enter searches the titles for it.
    if (!hasSearchFilter(parts) && /^\d+$/.test(parts.query ?? '')) {
        return {
            label: `Show the errors of the user ${parts.query}`,
            parts: { ...parts, user: parts.query, query: null },
        };
    }

    return null;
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
    /** Takes the filters of the text. Returns the ones that it did not take. */
    onFilter: (parts: SearchParts) => SearchRejection[];
    /** The filters of the URL that a text with no `key:` can set. */
    applied?: { user: string | null; url: string | null };
    /** Removes a filter of a guess and searches the titles for its text. */
    onSearchTitles?: (guess: SearchGuess) => void;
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
    applied,
    onSearchTitles,
    ref,
}: SearchInputProps) {
    const id = useId();
    const input = useRef<HTMLInputElement | null>(null);
    const examples = useRef<HTMLUListElement | null>(null);
    const [text, setText] = useState(value ?? '');
    const [sent, setSent] = useState(value);
    const [urlValue, setUrlValue] = useState(value);
    const [rejected, setRejected] = useState<SearchRejection[]>([]);
    const [guess, setGuess] = useState<SearchGuess | null>(null);
    const [showExamples, setShowExamples] = useState(false);

    if (value !== urlValue) {
        setUrlValue(value);

        if (value !== sent) {
            setText(value ?? '');
            setSent(value);
            setRejected([]);
        }
    }

    // The parent makes a new callback on each render. The timer calls the
    // newest one, so it sends with the newest filters.
    const latestOnSearch = useRef(onSearch);
    useEffect(() => {
        latestOnSearch.current = onSearch;
    });

    const send = useCallback((raw: string) => {
        const { query } = parseSearch(raw);
        setSent(query);
        latestOnSearch.current(query);
    }, []);

    useEffect(() => {
        const parts = parseSearch(text);

        // A filter waits for Enter: its value is not complete while the
        // person types.
        if (parts.query === sent || hasSearchFilter(parts)) {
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

    function change(next: string): void {
        setText(next);
        setRejected([]);
    }

    function apply(parts: SearchParts): void {
        const left = onFilter(parts);
        // What the list did not take stays in the field.
        setText(left.map((rejection) => rejection.token).join(' '));
        setRejected(left);
        setSent(parts.query);
        setGuess(
            parts.guess && {
                ...parts.guess,
                value: (parts.guess.filter === 'user'
                    ? parts.user
                    : parts.url) as string,
            },
        );
        input.current?.focus();
    }

    function exampleButtons(): HTMLButtonElement[] {
        return [...(examples.current?.querySelectorAll('button') ?? [])];
    }

    /** The focus that leaves the field and its menu closes the menu. */
    function closeOnLeave(event: FocusEvent): void {
        const next = event.relatedTarget;

        if (next !== input.current && !examples.current?.contains(next)) {
            setShowExamples(false);
        }
    }

    /** The arrows move in the menu of examples, and Escape closes it. */
    function moveInExamples(event: KeyboardEvent): void {
        const buttons = exampleButtons();
        const index = buttons.indexOf(event.target as HTMLButtonElement);
        const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];

        if (step !== undefined && buttons.length > 0) {
            event.preventDefault();
            const next = index < 0 && step < 0 ? 0 : index + step;
            (buttons[next] ?? input.current)?.focus();
        } else if (event.key === 'Escape' && showExamples && text === '') {
            event.preventDefault();
            event.stopPropagation();
            input.current?.focus();
            setShowExamples(false);
        }
    }

    const typed = parseSearch(text);
    const button = text.trim() === '' ? null : offer(typed);
    const instead =
        guess !== null && text === '' && applied?.[guess.filter] === guess.value
            ? guess
            : null;

    return (
        <div className="flex min-w-0 flex-1 flex-col items-start gap-1">
            <div className="relative w-full min-w-0">
                <label htmlFor={id} className="sr-only">
                    Search errors, users or URLs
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
                    placeholder="Search errors, users or URLs"
                    autoComplete="off"
                    autoCapitalize="off"
                    autoCorrect="off"
                    spellCheck={false}
                    enterKeyHint="search"
                    className="pr-11 pl-9 pointer-coarse:h-11 [&::-webkit-search-cancel-button]:hidden"
                    onFocus={() => setShowExamples(true)}
                    onBlur={closeOnLeave}
                    onChange={(event) => {
                        setShowExamples(true);
                        change(event.target.value);
                    }}
                    onKeyDown={(event) => {
                        if (event.key !== 'Enter') {
                            moveInExamples(event);
                            return;
                        }

                        event.preventDefault();

                        if (hasSearchFilter(typed)) {
                            apply(typed);
                        } else if (
                            onOpen &&
                            typed.query !== null &&
                            looksLikeShortId(typed.query)
                        ) {
                            setSent(typed.query);
                            onOpen(typed.query);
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
                            change('');
                            send('');
                            input.current?.focus();
                        }}
                    >
                        <X aria-hidden="true" className="size-4" />
                    </button>
                )}
                {showExamples && text === '' && instead === null && (
                    <ul
                        ref={examples}
                        aria-label="Search examples"
                        className="absolute top-full right-0 left-0 z-20 mt-1 rounded-md border bg-popover p-1 text-sm text-popover-foreground shadow-md sm:right-auto sm:min-w-80"
                    >
                        {EXAMPLES.map((example) => (
                            <li key={example.text}>
                                <button
                                    type="button"
                                    onBlur={closeOnLeave}
                                    onKeyDown={moveInExamples}
                                    className="flex w-full min-w-0 flex-wrap items-baseline justify-between gap-x-4 rounded-sm px-2 py-1.5 text-left focus-ring outline-none hover:bg-accent focus-visible:bg-accent pointer-coarse:min-h-10"
                                    onClick={() => {
                                        change(example.text);
                                        input.current?.focus();
                                    }}
                                >
                                    <span className="font-mono">
                                        {example.text}
                                    </span>
                                    <span className="text-muted-foreground">
                                        {example.label}
                                    </span>
                                </button>
                            </li>
                        ))}
                    </ul>
                )}
            </div>
            {hasSearchFilter(typed) && rejected.length === 0 && (
                <p className="text-sm text-muted-foreground">
                    Press Enter to filter.
                </p>
            )}
            {rejected.length > 0 && (
                <ul role="alert" className="text-sm text-muted-foreground">
                    {rejected.map((rejection) => (
                        <li key={rejection.token} className="wrap-anywhere">
                            {rejection.token}: {rejection.reason}
                        </li>
                    ))}
                </ul>
            )}
            {button && (
                <Button
                    variant="link"
                    size="sm"
                    className="h-auto max-w-full px-0 text-left wrap-anywhere whitespace-normal pointer-coarse:min-h-10"
                    onClick={() => apply(button.parts)}
                >
                    {button.label}
                </Button>
            )}
            {instead && onSearchTitles && (
                <Button
                    variant="link"
                    size="sm"
                    className="h-auto max-w-full px-0 text-left wrap-anywhere whitespace-normal pointer-coarse:min-h-10"
                    onClick={() => {
                        setGuess(null);
                        setText(instead.text);
                        setSent(instead.text);
                        onSearchTitles(instead);
                    }}
                >
                    Search the titles for {instead.text} instead
                </Button>
            )}
        </div>
    );
}
