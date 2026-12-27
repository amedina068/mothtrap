import { X } from 'lucide-react';
import { type ReactNode, useState } from 'react';

import { FieldShell } from '@/components/common/Field';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';

type PiiRulesProps = {
    useDefaults: boolean;
    rules: string[];
    onDefaultsChange: (value: boolean) => void;
    onRulesChange: (rules: string[]) => void;
    hideEmails: boolean;
    onHideEmailsChange: (value: boolean) => void;
    /** The first server error of the key words. */
    error?: string;
    allowed: string[];
    onAllowedChange: (names: string[]) => void;
    /** The first server error of the allowed keys. */
    allowedError?: string;
    disabled?: boolean;
};

const FULL_LIST =
    'https://github.com/amedina068/mothtrap/blob/main/docs/event-model.md#pii-rules';

const code = 'font-mono text-[0.8125rem] text-foreground';

/**
 * The PII rules of a project: the default rules of the ingest, extra key
 * words, and the keys that the default rules do not filter. A key that
 * contains a key word gets the value "[Filtered]".
 */
export function PiiRules({
    useDefaults,
    rules,
    onDefaultsChange,
    onRulesChange,
    hideEmails,
    onHideEmailsChange,
    error,
    allowed,
    onAllowedChange,
    allowedError,
    disabled = false,
}: PiiRulesProps) {
    return (
        <div className="flex flex-col gap-6">
            <div className="flex items-start gap-3">
                <Checkbox
                    id="scrub-defaults"
                    checked={useDefaults}
                    onCheckedChange={(checked) =>
                        onDefaultsChange(checked === true)
                    }
                    disabled={disabled}
                    aria-describedby="scrub-defaults-hint"
                    className="mt-0.5"
                />
                <div className="grid gap-1">
                    <Label htmlFor="scrub-defaults">
                        Use the default rules
                    </Label>
                    <p
                        id="scrub-defaults-hint"
                        className="text-sm text-muted-foreground"
                    >
                        Hides passwords, tokens, cookies and card numbers.{' '}
                        <a
                            href={FULL_LIST}
                            target="_blank"
                            rel="noopener noreferrer"
                            className="rounded-sm underline underline-offset-2 focus-ring"
                        >
                            Full list
                        </a>
                    </p>
                </div>
            </div>

            <div className="flex items-start gap-3">
                <Checkbox
                    id="hide-emails"
                    checked={useDefaults && hideEmails}
                    onCheckedChange={(checked) =>
                        onHideEmailsChange(checked === true)
                    }
                    disabled={disabled || !useDefaults}
                    aria-describedby="hide-emails-hint"
                    className="mt-0.5"
                />
                <div className="grid gap-1">
                    <Label htmlFor="hide-emails">Hide email addresses</Label>
                    <p
                        id="hide-emails-hint"
                        className="text-sm text-muted-foreground"
                    >
                        Hides each address in new events. The email of the user
                        and the tags stay.
                    </p>
                </div>
            </div>

            <KeyList
                id="new-rule"
                label="Extra key words"
                hint={
                    <>
                        A key that contains one of these words gets the value{' '}
                        <code className={code}>[Filtered]</code>, for example{' '}
                        <code className={code}>iban</code> or{' '}
                        <code className={code}>phone</code>.
                    </>
                }
                items={rules}
                onChange={onRulesChange}
                emptyText="No extra key words."
                addLabel="Add the word"
                placeholder="iban"
                error={error}
                disabled={disabled}
            />

            <KeyList
                id="new-allowed-key"
                label="Allowed keys"
                hint={
                    <>
                        Keys with these exact names are not hidden, for example{' '}
                        <code className={code}>session_kind</code> or{' '}
                        <code className={code}>user[session_kind]</code>. Do not
                        add a key that can have a secret.
                    </>
                }
                items={allowed}
                onChange={onAllowedChange}
                emptyText="No allowed keys."
                addLabel="Add the key"
                placeholder="session_kind"
                error={allowedError}
                disabled={disabled}
            />
        </div>
    );
}

type KeyListProps = {
    id: string;
    label: string;
    hint: ReactNode;
    items: string[];
    onChange: (items: string[]) => void;
    emptyText: string;
    addLabel: string;
    placeholder: string;
    error?: string;
    disabled: boolean;
};

/** A list of key names with an input for the next name. */
function KeyList({
    id,
    label,
    hint,
    items,
    onChange,
    emptyText,
    addLabel,
    placeholder,
    error,
    disabled,
}: KeyListProps) {
    // The text of the next name. It is not a server value.
    const [draft, setDraft] = useState('');

    function addItem(): void {
        const value = draft.trim().toLowerCase();

        if (value && !items.includes(value)) {
            onChange([...items, value]);
        }

        setDraft('');
    }

    return (
        <FieldShell id={id} label={label} hint={hint} error={error}>
            {(control) => (
                <div className="grid gap-3">
                    {items.length > 0 ? (
                        <ul className="flex flex-wrap gap-2">
                            {items.map((item) => (
                                <li
                                    key={item}
                                    className="inline-flex max-w-full items-center gap-1 rounded-md bg-muted py-0.5 pr-0.5 pl-2.5 font-mono text-[0.8125rem] text-foreground"
                                >
                                    <span className="truncate">{item}</span>
                                    {!disabled && (
                                        <Button
                                            type="button"
                                            variant="ghost"
                                            size="icon-xs"
                                            aria-label={`Remove ${item}`}
                                            onClick={() =>
                                                onChange(
                                                    items.filter(
                                                        (other) =>
                                                            other !== item,
                                                    ),
                                                )
                                            }
                                        >
                                            <X aria-hidden />
                                        </Button>
                                    )}
                                </li>
                            ))}
                        </ul>
                    ) : (
                        <p className="text-sm text-muted-foreground">
                            {emptyText}
                        </p>
                    )}

                    <div className="flex gap-2">
                        <Input
                            {...control}
                            value={draft}
                            onChange={(event) => setDraft(event.target.value)}
                            onKeyDown={(event) => {
                                if (event.key === 'Enter') {
                                    event.preventDefault();
                                    addItem();
                                }
                            }}
                            maxLength={64}
                            placeholder={placeholder}
                            autoComplete="off"
                            spellCheck={false}
                            disabled={disabled}
                            className="font-mono"
                        />
                        {!disabled && (
                            <Button
                                type="button"
                                variant="outline"
                                disabled={!draft.trim()}
                                onClick={addItem}
                            >
                                {addLabel}
                            </Button>
                        )}
                    </div>
                </div>
            )}
        </FieldShell>
    );
}
