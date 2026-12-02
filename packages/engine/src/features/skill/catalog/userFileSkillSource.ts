import { join } from 'pathe';

import { createDecorator, type ServiceIdentifier } from '@hilbras/omnicode-base/di/instantiation';
import { Disposable, DisposableStore } from '@hilbras/omnicode-base/di/lifecycle';
import { Emitter, type Event } from '@hilbras/omnicode-base/event';
import { LifecycleScope } from '#/app/scopes';
import { ScopeActivation, registerScopedService } from '@hilbras/omnicode-base/di/scope';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import { IConfigService } from '#/app/config/config';
import { TimeoutTimer } from '@hilbras/omnicode-base/utils/timer';
import { subtreeWatchFilter } from '@hilbras/omnicode-base/utils/paths';
import { watchCandidates } from '#human/utils/watch';

import {
  MERGE_ALL_AVAILABLE_SKILLS_SECTION,
  type MergeAllAvailableSkillsConfig,
} from './configSection';
import { ISkillDiscovery } from './skillDiscovery';
import { userGenericSkillsEnabled, userRoots } from './skillRoots';
import { SKILL_SOURCE_PRIORITY, type ISkillSource, type SkillContribution } from './skillSource';

export interface IUserFileSkillSource extends ISkillSource {
  readonly _serviceBrand: undefined;
}

export const IUserFileSkillSource: ServiceIdentifier<IUserFileSkillSource> =
  createDecorator<IUserFileSkillSource>('userFileSkillSource');

const WATCH_DEBOUNCE_MS = 200;

export class UserFileSkillSource extends Disposable implements IUserFileSkillSource {
  declare readonly _serviceBrand: undefined;

  readonly id = 'user';
  readonly priority = SKILL_SOURCE_PRIORITY.user;
  private readonly onDidChangeEmitter = this._register(new Emitter<void>());
  readonly onDidChange: Event<void> = this.onDidChangeEmitter.event;
  private readonly watchDebounce = this._register(new TimeoutTimer());
  private readonly watchResources = this._register(new DisposableStore());
  private watchReady: Promise<void> = Promise.resolve();

  constructor(
    @ISkillDiscovery private readonly discovery: ISkillDiscovery,
    @IBootstrapService private readonly bootstrap: IBootstrapService,
    @IConfigService private readonly config: IConfigService,
  ) {
    super();
    this._register(
      this.config.onDidSectionChange((event) => {
        if (event.domain === MERGE_ALL_AVAILABLE_SKILLS_SECTION) this.onDidChangeEmitter.fire();
      }),
    );
    if ((this.bootstrap.args.skillDirs?.length ?? 0) === 0) {
      this.watchUserSkillRoots();
    }
  }

  async load(): Promise<SkillContribution> {
    await this.watchReady;
    if ((this.bootstrap.args.skillDirs?.length ?? 0) > 0) {
      return { skills: [] };
    }
    await this.config.ready;
    const mergeAllAvailableSkills =
      this.config.get<MergeAllAvailableSkillsConfig>(MERGE_ALL_AVAILABLE_SKILLS_SECTION) ?? true;
    return this.discovery.discover(
      await userRoots(this.bootstrap.homeDir, this.bootstrap.osHomeDir, {
        mergeAllAvailableSkills,
        includeGenericUserSkills: userGenericSkillsEnabled(),
      }),
    );
  }

  private watchUserSkillRoots(): void {
    const candidatesByBase = new Map<string, string[]>();
    const addTarget = (base: string, candidate: string): void => {
      const candidates = candidatesByBase.get(base);
      if (candidates === undefined) candidatesByBase.set(base, [candidate]);
      else candidates.push(candidate);
    };
    addTarget(this.bootstrap.homeDir, join(this.bootstrap.homeDir, 'skills'));
    if (userGenericSkillsEnabled()) {
      addTarget(this.bootstrap.osHomeDir, join(this.bootstrap.osHomeDir, '.agents', 'skills'));
    }
    const ready: Promise<void>[] = [];
    for (const [base, candidates] of candidatesByBase) {
      const handle = watchCandidates(base, candidates, {
        ignored: subtreeWatchFilter(base, candidates),
        signal: true,
      });
      this.watchResources.add(handle);
      this.watchResources.add(
        handle.onDidChange(() => {
          this.watchDebounce.cancelAndSet(() => {
            this.onDidChangeEmitter.fire();
          }, WATCH_DEBOUNCE_MS);
        }),
      );
      ready.push(handle.ready);
    }
    this.watchReady = Promise.all(ready).then(() => undefined);
  }
}

registerScopedService(
  LifecycleScope.App,
  IUserFileSkillSource,
  UserFileSkillSource,
  ScopeActivation.OnScopeCreated,
  'skillCatalog',
);
