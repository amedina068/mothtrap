import { X } from 'lucide-react';
import { useState } from 'react';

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
    /** The first server error of the key words. */
    error?: string;
    disabled?: boolean;
};

const code = 'font-mono text-[0.8125rem] text-foreground';

/**
 * The PII rules of a project: the default rules of the ingest, and extra
 * key words. A key that contains a key word gets the value "[Filtered]".
 */
export function PiiRules({
    useDefaults,
    rules,
    onDefaultsChange,
    onRulesChange,
    error,
    disabled = false,
}: PiiRulesProps) {
    // The text of the next key word. It is not a server value.
    const [draft, setDraft] = useState('');

    function addRule(): void {
        const value = draft.trim().toLowerCase();

        if (value && !rules.includes(value)) {
            onRulesChange([...rules, value]);
        }

        setDraft('');
    }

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
                        Filter the values of sensitive keys (password, token,
                        secret, session, signature, dsn and more), cookies, the
                        Authorization header and card numbers. In text, also
                        filter email addresses, Bearer tokens, JSON Web Tokens,
                        rustybar keys, password hashes and URL passwords. In
                        URLs, filter path parts that look like tokens. The
                        rustybar SDKs use the same rules.
                    </p>
                </div>
            </div>

            <FieldShell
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
                error={error}
            >
                {(control) => (
                    <div className="grid gap-3">
                        {rules.length > 0 ? (
                            <ul className="flex flex-wrap gap-2">
                                {rules.map((rule) => (
                                    <li
                                        key={rule}
                                        className="inline-flex max-w-full items-center gap-1 rounded-md bg-muted py-0.5 pr-0.5 pl-2.5 font-mono text-[0.8125rem] text-foreground"
                                    >
                                        <span className="truncate">{rule}</span>
                                        {!disabled && (
                                            <Button
                                                type="button"
                                                variant="ghost"
                                                size="icon-xs"
                                                aria-label={`Remove ${rule}`}
                                                onClick={() =>
                                                    onRulesChange(
                                                        rules.filter(
                                                            (item) =>
                                                                item !== rule,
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
                                No extra key words.
                            </p>
                        )}

                        <div className="flex gap-2">
                            <Input
                                {...control}
                                value={draft}
                                onChange={(event) =>
                                    setDraft(event.target.value)
                                }
                                onKeyDown={(event) => {
                                    if (event.key === 'Enter') {
                                        event.preventDefault();
                                        addRule();
                                    }
                                }}
                                maxLength={64}
                                placeholder="iban"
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
                                    onClick={addRule}
                                >
                                    Add the word
                                </Button>
                            )}
                        </div>
                    </div>
                )}
            </FieldShell>
        </div>
    );
}
