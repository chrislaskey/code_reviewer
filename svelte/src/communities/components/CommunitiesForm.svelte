<!-- The fields of a community, for the New and Edit pages: its name, and
     who finds it and how others join, bound to the page's, with the
     messages a write came back with. See
     docs/design/communities-visibility-and-joining.md. -->
<script>
  import { t } from "ttag";
  import { Button, ErrorMessage, FieldErrors, Input, Label, Select } from "../../lib/components/index.js";

  /**
   * @typedef {Object} Props
   * @property {string} name
   * @property {string} [visibility] `public` or `private`; the choice is shown when given
   * @property {string} [joinPolicy] `open`, `request` or `invite`
   * @property {string} submitText
   * @property {Record<string, string[]>} [errors] a FormError's, by field
   * @property {string} [error]
   * @property {boolean} [busy]
   * @property {boolean} [disabled] when it cannot be sent now
   * @property {() => void} onsubmit
   */

  /** @type {Props} */
  let {
    name = $bindable(""),
    visibility = $bindable(),
    joinPolicy = $bindable(),
    submitText,
    errors = {},
    error = "",
    busy = false,
    disabled = false,
    onsubmit,
  } = $props();

  const ACCESS_CHOICES = [
    { visibility: "public", joinPolicy: "open", label: t`Public: anyone can find and join it` },
    { visibility: "public", joinPolicy: "request", label: t`Public: anyone can find it and ask to join` },
    { visibility: "private", joinPolicy: "invite", label: t`Private: only people invited can see and join it` },
  ];

  /** @param {Event & { currentTarget: HTMLSelectElement }} event */
  function chooseAccess(event) {
    const chosen = ACCESS_CHOICES[Number(event.currentTarget.value)];
    visibility = chosen.visibility;
    joinPolicy = chosen.joinPolicy;
  }

  let accessChosen = $derived(
    ACCESS_CHOICES.findIndex((choice) => choice.visibility === visibility && choice.joinPolicy === joinPolicy),
  );

  /** @param {SubmitEvent} event */
  function submit(event) {
    event.preventDefault();
    onsubmit();
  }
</script>

<form onsubmit={submit} class="flex flex-col gap-3">
  <Label text={t`Name`}>
    <Input bind:value={name} maxlength="80" disabled={busy || disabled} />
    <FieldErrors {errors} fields={["name"]} />
  </Label>
  {#if visibility !== undefined}
    <Label text={t`Who can find and join it`}>
      <Select value={String(accessChosen)} onchange={chooseAccess} disabled={busy || disabled}>
        {#each ACCESS_CHOICES as choice, index (index)}
          <option value={String(index)}>{choice.label}</option>
        {/each}
      </Select>
      <FieldErrors {errors} fields={["visibility", "join_policy"]} />
    </Label>
  {/if}
  {#if error && Object.keys(errors).length === 0}
    <ErrorMessage message={error} />
  {/if}
  <div>
    <Button variant="primary" type="submit" disabled={busy || disabled}>{submitText}</Button>
  </div>
</form>
