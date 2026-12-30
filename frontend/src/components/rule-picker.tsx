import { Choice } from '@/components/ui/field';
import { gameInfo } from '@/lib/engine';
import type { RuleOptions, Setting } from '@/types';

function SettingChoice({ setting, rules, onChange }: { setting: Setting; rules: RuleOptions; onChange: (rules: RuleOptions) => void }) {
  const chosen = setting.choices.find((c) => c.id === rules[setting.id])!;
  return (
    <div>
      <Choice
        label={setting.name}
        value={chosen.id}
        options={setting.choices.map((c) => ({ value: c.id, label: c.name }))}
        onChange={(id) => onChange({ ...rules, [setting.id]: id } as RuleOptions)}
      />
      <p className="mt-1.5 text-sm text-muted-foreground">{chosen.summary}</p>
    </div>
  );
}

/** The ruleset, and the other settings folded away. */
export function RulePicker({ rules, onChange }: { rules: RuleOptions; onChange: (rules: RuleOptions) => void }) {
  const [ruleset, ...others] = gameInfo().settings;
  const changed = others.filter((s) => rules[s.id] !== s.choices[0].id).length;
  return (
    <div className="space-y-3">
      <SettingChoice setting={ruleset} rules={rules} onChange={onChange} />
      <details className="rounded-lg border bg-card px-3">
        <summary className="cursor-pointer py-3 text-sm font-medium">
          More options
          <span className="font-normal text-muted-foreground">{changed ? `, ${changed} changed` : ', all as usual'}</span>
        </summary>
        <div className="space-y-4 pb-3">
          {others.map((s) => (
            <SettingChoice key={s.id} setting={s} rules={rules} onChange={onChange} />
          ))}
        </div>
      </details>
    </div>
  );
}
