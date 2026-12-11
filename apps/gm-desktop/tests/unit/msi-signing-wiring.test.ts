/**
 * Gates on the MSI signing wiring.
 *
 * ## Why this exists
 *
 * `release.yml` shipped a draft release whose body said, unconditionally,
 *
 *     **Unsigned.** No code-signing certificate is configured for this project
 *
 * That was true when it was written. The moment signing was switched on the
 * sentence became a lie, and a draft release that misdescribes its own
 * artifacts is worse than one that says nothing: the sentence is what a human
 * reads before pressing Publish.
 *
 * The failure this file guards against is not "someone forgot to sign". It is
 * the quieter one: the workflow believing it signed, or the release claiming
 * something the build did not establish. Both are checked here rather than
 * trusted.
 *
 * ## What each gate actually holds
 *
 * 1. `release.yml` signs with `-Required` WHEN a certificate is configured.
 *    Without `-Required` a missing secret is a printed NOTE and exit 0 —
 *    correct for a pull request, and wrong for the job whose artifacts get
 *    distributed.
 *    [DECIDED 2026-12-11] Both the assert step and the sign step are guarded
 *    by `if: env.GITGIT_MSI_PFX_BASE64 != ''`, so with no certificate
 *    configured they are SKIPPED and the MSIs ship unsigned. That is a
 *    deliberate reversal of the fail-closed behaviour this file was written
 *    against; what replaced it is gate 4 below, which got stricter.
 *    [FACT] The condition reads the JOB-level variable and not `secrets.`:
 *    the `secrets` context is not available in an `if:`, and a workflow file
 *    that reads it there is rejected by GitHub before any job starts.
 * 2. `gm-desktop.yml` signs WITHOUT `-Required`. The mirror image: secrets are
 *    withheld from fork pull requests, so requiring them would redden every
 *    such PR while adding no safety.
 * 3. Signing runs before `verify-msi.ps1` in both jobs. Signing changes the
 *    bytes, and the verifier cross-checks `manifest.json` against the files on
 *    disk, so verifying first would compare signed files against the hashes
 *    recorded for unsigned ones.
 * 4. The release body AND the release title take their signing claim from a
 *    step output. A hardcoded "Unsigned" is a stale claim the moment signing
 *    works, and a hardcoded "Signed" would be worse — it would be a claim
 *    nothing verified. [DECIDED 2026-12-11] An unsigned result is no longer
 *    refused; it is stated, in the body and in the title, because the release
 *    path now ships unsigned installers. What is still refused is a signing
 *    status that cannot be stated at all.
 *
 * These are structural assertions over YAML. Nothing here executes a signing
 * operation; `sign-msi.ps1` proves itself by running, and this proves the
 * workflows call it the way they have to.
 */
import { describe, expect, it } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parse } from 'yaml';

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..', '..', '..', '..');
const WORKFLOW_DIR = join(REPO_ROOT, '.github', 'workflows');
const APP_DIR = join(REPO_ROOT, 'apps', 'gm-desktop');

interface WfStep {
  name?: string;
  run?: string;
  shell?: string;
  uses?: string;
  with?: Record<string, unknown>;
  env?: Record<string, unknown>;
  if?: string;
}

interface WfJob {
  steps?: WfStep[];
  outputs?: Record<string, unknown>;
  env?: Record<string, unknown>;
  if?: string;
}

interface WfDoc {
  jobs?: Record<string, WfJob>;
}

function load(file: string): WfDoc {
  return parse(readFileSync(join(WORKFLOW_DIR, file), 'utf8')) as WfDoc;
}

/** The steps of one job, in order. */
function jobSteps(doc: WfDoc, job: string): WfStep[] {
  const steps = doc.jobs?.[job]?.steps;
  if (!steps) throw new Error(`${job} has no steps`);
  return steps;
}

/** Index of the first step whose `run:` invokes the given script, or -1. */
function indexOfScript(steps: WfStep[], script: string): number {
  return steps.findIndex((s) => typeof s.run === 'string' && s.run.includes(script));
}

const RELEASE = load('release.yml');
const DESKTOP = load('gm-desktop.yml');
const SCRIPT = join(APP_DIR, 'scripts', 'sign-msi.ps1');
const SIGN_SCRIPT = 'sign-msi.ps1';
const VERIFY_SCRIPT = 'verify-msi.ps1';

describe('msi signing — the release path signs with -Required when a certificate is configured', () => {
  it('release.yml signs the MSIs with -Required', () => {
    const steps = jobSteps(RELEASE, 'msi');
    const i = indexOfScript(steps, SIGN_SCRIPT);
    expect(i, `release.yml msi job never calls ${SIGN_SCRIPT}`).toBeGreaterThanOrEqual(0);

    const run = steps[i].run as string;
    expect(
      run,
      'release.yml signs without -Required, so a missing certificate is a NOTE and exit 0. ' +
        'That is right for a pull request and wrong for the job whose artifacts are distributed.'
    ).toMatch(/-Required\b/);
  });

  it('both the assert step and the sign step are skipped when no certificate secret exists', () => {
    const steps = jobSteps(RELEASE, 'msi');
    const sign = steps[indexOfScript(steps, SIGN_SCRIPT)];
    const assert = steps.find(
      (s) => typeof s.run === 'string' && s.run.includes('assert-signing-config.ps1')
    );

    expect(assert, 'release.yml msi job never calls assert-signing-config.ps1').toBeDefined();

    // [DECIDED 2026-12-11] Without this guard the release path fails closed on
    // a repository that has bought no certificate: a red run and no release at
    // all, which is how v0.2.0's first run (48432922280) ended. The condition
    // reads the job-level environment variable rather than the secret, because
    // GitHub rejects a workflow file that reads `secrets.` in an `if:`.
    // [FACT] It cannot tell a missing secret from a secret whose value is
    // empty: both arrive as the empty string, so both skip these two steps and
    // the installers ship unsigned. This repository is in the second state
    // today, and the draft release states it rather than claiming otherwise.
    for (const [label, step] of [
      ['the assert step', assert],
      ['the sign step', sign],
    ] as const) {
      const condition = String(step?.if ?? '');
      expect(
        condition,
        `${label} is not guarded, so a repository with no certificate produces a red run and no release`
      ).toMatch(/env\.GITGIT_MSI_PFX_BASE64\s*!=\s*''/);
    }
  });

  it('the msi job maps the signing secrets at job level, which is what those conditions read', () => {
    // [FACT] The two conditions above read `env.GITGIT_MSI_PFX_BASE64`, and an
    // `env` context entry that no job declares is the empty string. Without
    // this mapping a repository that HAS bought a certificate would skip both
    // steps and ship unsigned installers while nothing in the run said why.
    const env = RELEASE.jobs?.['msi']?.env ?? {};
    expect(
      Object.keys(env),
      'the msi job declares no job-level env, so the `if:` on the signing steps reads an undefined variable'
    ).toEqual(expect.arrayContaining(['GITGIT_MSI_PFX_BASE64', 'GITGIT_MSI_PFX_PASSWORD']));
    expect(
      String(env.GITGIT_MSI_PFX_BASE64),
      'the job-level variable must come from the repository secret'
    ).toMatch(/secrets\.MSI_SIGN_PFX_BASE64/);
    expect(
      String(env.GITGIT_MSI_PFX_PASSWORD),
      'the job-level variable must come from the repository secret'
    ).toMatch(/secrets\.MSI_SIGN_PFX_PASSWORD/);
  });

  it('no workflow decides with the secrets context, which GitHub rejects in an if:', () => {
    // [FACT] Not hypothetical: the first version of this change guarded the two
    // steps with `if: ${{ secrets.MSI_SIGN_PFX_BASE64 != '' }}`. The run created
    // for the branch push failed with no jobs at all and "This run likely
    // failed because of a workflow file issue" — GitHub does not make the
    // `secrets` context available to an `if:` conditional.
    const offenders: string[] = [];
    for (const file of readdirSync(WORKFLOW_DIR).filter((f) => f.endsWith('.yml'))) {
      const doc = load(file);
      for (const [jobId, job] of Object.entries(doc.jobs ?? {})) {
        if (typeof (job as WfJob).if === 'string' && /secrets\./.test(String((job as WfJob).if))) {
          offenders.push(`${file} :: ${jobId} (job-level if)`);
        }
        for (const step of job.steps ?? []) {
          if (/secrets\./.test(String(step.if ?? ''))) {
            offenders.push(`${file} :: ${jobId} :: ${step.name ?? '(unnamed step)'}`);
          }
        }
      }
    }
    expect(
      offenders,
      'these conditions read the secrets context. GitHub rejects a workflow file that does that in an `if:`, ' +
        'so the run fails before any job starts. Map the secret into a job-level `env:` and test that instead.'
    ).toEqual([]);
  });

  it('the certificate reaches the script as an environment variable, not an argument', () => {
    const steps = jobSteps(RELEASE, 'msi');
    const i = indexOfScript(steps, SIGN_SCRIPT);
    const env = steps[i].env ?? {};

    // `signtool /p <password>` would put the passphrase in the process command
    // line. The script avoids that by importing the pfx and signing by
    // thumbprint, which only works if the password arrives through env.
    expect(Object.keys(env), 'the signing step declares no env').toEqual(
      expect.arrayContaining(['GITGIT_MSI_PFX_BASE64', 'GITGIT_MSI_PFX_PASSWORD'])
    );
    expect(Object.values(env).join('\n')).toMatch(/secrets\./);
    expect(
      steps[i].run as string,
      'the passphrase must not appear in the step body; it is read from the environment'
    ).not.toMatch(/PASSWORD\s*=\s*['"][^'"]/i);
  });

  it('signing happens before verification, in both msi jobs', () => {
    for (const [label, doc] of [
      ['release.yml', RELEASE],
      ['gm-desktop.yml', DESKTOP],
    ] as const) {
      const steps = jobSteps(doc, 'msi');
      const sign = indexOfScript(steps, SIGN_SCRIPT);
      const verify = indexOfScript(steps, VERIFY_SCRIPT);

      expect(sign, `${label} msi job does not sign`).toBeGreaterThanOrEqual(0);
      expect(verify, `${label} msi job does not verify`).toBeGreaterThanOrEqual(0);
      expect(
        sign,
        `${label} verifies before it signs. Signing changes the bytes, and verify-msi.ps1 ` +
          `cross-checks manifest.json against the files on disk, so it would compare signed ` +
          `files against the hashes recorded before signing.`
      ).toBeLessThan(verify);
    }
  });
});

describe('msi signing — the pull-request path does not require it', () => {
  it('gm-desktop.yml signs WITHOUT -Required', () => {
    const steps = jobSteps(DESKTOP, 'msi');
    const i = indexOfScript(steps, SIGN_SCRIPT);
    expect(i, `gm-desktop.yml msi job never calls ${SIGN_SCRIPT}`).toBeGreaterThanOrEqual(0);
    expect(
      steps[i].run as string,
      'the pull-request job must not pass -Required: GitHub withholds secrets from fork pull ' +
        'requests, so this would redden every such PR while adding no safety.'
    ).not.toMatch(/-Required\b/);
  });
});

describe('msi signing — the release body states what was built', () => {
  const releaseStep = (RELEASE.jobs?.['draft-release']?.steps ?? []).find(
    (s) => typeof s.uses === 'string' && s.uses.startsWith('softprops/action-gh-release')
  );

  it('found the release-creating step', () => {
    expect(releaseStep).toBeDefined();
  });

  it('the body contains no hardcoded signing claim', () => {
    const body = String((releaseStep?.with as Record<string, unknown>)?.body ?? '');
    expect(body.length, 'the release step declares no body').toBeGreaterThan(0);

    // Either spelling is a claim. Whichever is written becomes false the
    // moment the configuration changes, and nothing re-checks it.
    expect(
      body,
      'the release body hardcodes a signing claim. A draft release that misdescribes its own ' +
        'artifacts is worse than one that says nothing, because that sentence is what a human ' +
        'reads before pressing Publish. Derive it from a step output instead.'
    ).not.toMatch(/\*\*(Un)?[Ss]igned\.?\*\*/);

    expect(
      body,
      'the body must interpolate the notice derived from the manifest that was built'
    ).toContain('${{ steps.signing.outputs.notice }}');
  });

  it('the notice is derived from the manifest, and an unsigned result is STATED', () => {
    const steps = jobSteps(RELEASE, 'draft-release');
    const i = steps.findIndex((s) => s.name?.includes('signing notice'));
    expect(i, 'no step derives the signing notice').toBeGreaterThanOrEqual(0);

    const run = steps[i].run as string;
    expect(run, 'the notice must read the staged manifest').toContain('msi-manifest.json');
    expect(run, 'the notice must read the signing block').toMatch(/\.signing\.signed/);

    // [DECIDED 2026-12-11] Both outcomes are written, and each one names
    // itself. An unsigned release used to be refused outright; it is now
    // stated, because the release path ships unsigned installers when no
    // certificate is configured.
    expect(run, 'the unsigned branch writes no notice').toMatch(/\*\*Unsigned\.\*\*/);
    expect(run, 'the signed branch writes no notice').toMatch(/\*\*Signed\.\*\*/);
    expect(
      run,
      'the unsigned branch must mark the release title too, or the title would claim more than the body'
    ).toMatch(/title=\(unsigned draft\)/);
    expect(
      run,
      'the unsigned branch still refuses to attach a release. The release path now ships unsigned installers and says so.'
    ).not.toMatch(/Refusing to attach an unsigned release/);

    // What is still refused is a signing status that cannot be STATED: with no
    // manifest in the staging directory neither sentence would be true.
    expect(
      run,
      'a missing manifest must still fail the job, because then the signing status cannot be stated at all'
    ).toMatch(/exit 1/);
  });

  it('the release title carries the unsigned marker only when the installers are unsigned', () => {
    const name = String((releaseStep?.with as Record<string, unknown>)?.name ?? '');
    expect(name.length, 'the release step declares no name').toBeGreaterThan(0);
    expect(
      name,
      'the title is hardcoded. It must take the marker from the same manifest-derived step output as the body, ' +
        'or the title would claim something the build did not establish.'
    ).toContain('${{ steps.signing.outputs.title }}');
  });
});

describe('the signing script itself', () => {
  const source = readFileSync(SCRIPT, 'utf8');

  it('exists where the workflows look for it', () => {
    expect(source.length, `${SIGN_SCRIPT} is missing or empty`).toBeGreaterThan(0);
  });

  it('has the -Required switch the workflows pass', () => {
    expect(source).toMatch(/\[switch\]\$Required/);
  });

  it('reads the credential from the environment, never from a parameter', () => {
    expect(source).toMatch(/\$env:GITGIT_MSI_PFX_BASE64/);
    expect(source).toMatch(/\$env:GITGIT_MSI_PFX_PASSWORD/);
    expect(
      source,
      'the script must not accept the pfx or passphrase as a parameter; that would put them ' +
        'where every other process on the runner can read them'
    ).not.toMatch(/\[string\]\$PfxPassword/);
    expect(source).not.toMatch(/\[string\]\$Pfx(Path|File)?\b/);
  });

  it('refuses to continue when -Required and no certificate is configured', () => {
    // The exact branch a silent skip would live in. Anchored on the head of
    // the branch rather than on its printed message: `if ($Required)` comes
    // BEFORE the NOTE string, so a window opened at the message misses it and
    // the gate fails on a script that is behaving correctly.
    const head = source.indexOf('IsNullOrWhiteSpace($pfxBase64)');
    expect(head, 'the missing-credential branch is gone').toBeGreaterThanOrEqual(0);
    const branch = source.slice(head, head + 1400);

    // Both outcomes must be present in the same branch: fail when required,
    // exit cleanly when not.
    expect(branch, 'no -Required check in the missing-credential branch').toMatch(/if \(\$Required\)/);
    expect(branch, 'no failure when signing is required but unavailable').toMatch(/throw/);
    expect(branch, 'no clean exit when signing is optional and unavailable').toMatch(/exit 0/);

    // And the throw has to come first, or `-Required` is decorative.
    expect(
      branch.indexOf('throw'),
      'the throw comes after the exit 0, so -Required never takes effect'
    ).toBeLessThan(branch.indexOf('exit 0'));
  });

  it('fails rather than reporting success when signtool is missing', () => {
    // A signing step that cannot find its signer and reports success anyway
    // is the same shape as the defect this whole file came out of.
    const idx = source.indexOf('signtool.exe was not found');
    expect(idx, 'the missing-signtool failure is gone').toBeGreaterThanOrEqual(0);
    expect(source.slice(Math.max(0, idx - 400), idx)).toMatch(/throw/);
  });

  it('refreshes manifest.json, because signing changes the bytes', () => {
    expect(
      source,
      'the script must rewrite manifest.json after signing. build-msi.ps1 records the hash of ' +
        'the UNSIGNED files; without this the manifest would describe installers that no longer ' +
        'exist, and verify-msi.ps1 would compare signed files against those stale hashes.'
    ).toMatch(/manifest\.json/);
    expect(source).toMatch(/Get-FileHash/);
    expect(source).toMatch(/Add-Member\s+-NotePropertyName signing/);
  });

  it('removes the certificate and the .pfx on every exit path', () => {
    const finallyIdx = source.lastIndexOf('finally');
    expect(finallyIdx, 'the script has no finally block').toBeGreaterThanOrEqual(0);
    const tail = source.slice(finallyIdx);
    expect(tail, 'the certificate is left in Cert:\\CurrentUser\\My').toMatch(
      /Cert:\\CurrentUser\\My/
    );
    expect(tail, 'the temporary .pfx is left on disk').toMatch(/Remove-Item/);
  });

  it('documents the exit codes, like the other scripts in this directory', () => {
    // verify-msi.ps1 and build-msi.ps1 both do this, and a script that can
    // return a non-zero code with no stated meaning is a script the workflow
    // cannot wrap correctly.
    expect(source).toMatch(/\.NOTES/);
    expect(source).toMatch(/Exit codes/);
    expect(source).toMatch(/#requires -Version 7/);
  });
});

describe('the workflows the gate reads are the ones on disk', () => {
  it('found all five workflows', () => {
    // A gate that silently reads nothing is a gate that passed.
    const files = readdirSync(WORKFLOW_DIR).filter((f) => f.endsWith('.yml'));
    expect(files.length).toBeGreaterThanOrEqual(5);
    expect(files).toContain('release.yml');
    expect(files).toContain('gm-desktop.yml');
  });
});
